use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::path::Path;
use std::{any::Any, collections::HashMap, path::PathBuf};

use crate::common::uuid::{ControllerUuid, FolderUuid, ResourceUuid};
use crate::{ProjectMeta, egui};
use serde::{Deserialize, Serialize};

use crate::DeserializeControllerF;
use crate::common::controller::{ColorBundle, ColorHierarchyNode, HierarchyNode};

use super::entity::EntityUuid;
use super::eref::ERef;
use super::{
    controller::DiagramController,
    ufoption::UFOption,
    uuid::{ModelUuid, ViewUuid},
};

pub fn no_dependencies<T>(_t: &T) -> Vec<EntityUuid> {
    vec![]
}

pub trait FsWriteAbstraction {
    fn write_manifest_file(&mut self, bytes: &[u8]) -> Result<(), std::io::Error>;
    fn write_source_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), std::io::Error>;
}

pub struct FsRawWriter<'a> {
    root: &'a Path,
    project_file_name: &'a OsStr,
    sources_folder: &'a OsStr,
}

impl<'a> FsRawWriter<'a> {
    pub fn new(
        root: &'a Path,
        project_file_name: &'a OsStr,
        sources_folder: &'a OsStr,
    ) -> Result<Self, std::io::Error> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .create(root.join(sources_folder).join("resources"))?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .create(root.join(sources_folder).join("models"))?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .create(root.join(sources_folder).join("views"))?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .create(root.join(sources_folder).join("controllers"))?;

        Ok(Self {
            root,
            project_file_name,
            sources_folder,
        })
    }
}

impl FsWriteAbstraction for FsRawWriter<'_> {
    fn write_manifest_file(&mut self, bytes: &[u8]) -> Result<(), std::io::Error> {
        let path = self.root.join(self.project_file_name);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&path)?;
        file.write_all(bytes)
    }
    fn write_source_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), std::io::Error> {
        let path = self.root.join(self.sources_folder).join(path);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&path)?;
        file.write_all(bytes)
    }
}

pub struct ZipFsWriter<'a> {
    zip: zip::ZipWriter<std::io::Cursor<Vec<u8>>>,
    project_file_name: &'a str,
    sources_folder: &'a str,
}

impl<'a> ZipFsWriter<'a> {
    pub fn new(project_file_name: &'a str, sources_folder: &'a str) -> Self {
        Self {
            zip: zip::ZipWriter::new(std::io::Cursor::new(Vec::new())),
            project_file_name,
            sources_folder,
        }
    }

    pub fn into_bytes(self) -> Result<Vec<u8>, std::io::Error> {
        Ok(self.zip.finish()?.into_inner())
    }
}

impl FsWriteAbstraction for ZipFsWriter<'_> {
    fn write_manifest_file(&mut self, bytes: &[u8]) -> Result<(), std::io::Error> {
        self.zip.start_file(
            self.project_file_name,
            zip::write::SimpleFileOptions::default(),
        )?;
        self.zip.write_all(bytes)
    }
    fn write_source_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), std::io::Error> {
        let path = format!("{}/{}", self.sources_folder, path);
        self.zip
            .start_file(path, zip::write::SimpleFileOptions::default())?;
        self.zip.write_all(bytes)
    }
}

pub trait FsReadAbstraction {
    fn read_manifest_file(&mut self) -> Result<Vec<u8>, std::io::Error>;
    fn set_source_folder(&mut self, sources_folder: &str);
    fn read_source_file(&mut self, path: &str) -> Result<Vec<u8>, std::io::Error>;
}

pub struct FsRawReader {
    root: PathBuf,
    project_file_name: OsString,
    sources_folder: String,
}

impl<'a> FsRawReader {
    pub fn new(root: PathBuf, project_file_name: OsString) -> Result<Self, std::io::Error> {
        Ok(Self {
            root,
            project_file_name,
            sources_folder: ".".to_owned(),
        })
    }
}

impl FsReadAbstraction for FsRawReader {
    fn read_manifest_file(&mut self) -> Result<Vec<u8>, std::io::Error> {
        let path = self.root.join(&self.project_file_name);
        let mut file = std::fs::File::open(path)?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        Ok(data)
    }
    fn set_source_folder(&mut self, sources_folder: &str) {
        self.sources_folder = sources_folder.to_owned();
    }
    fn read_source_file(&mut self, path: &str) -> Result<Vec<u8>, std::io::Error> {
        let path = self.root.join(&self.sources_folder).join(path);
        let mut file = std::fs::File::open(path)?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        Ok(data)
    }
}

pub struct ZipFsReader<'a> {
    zip: zip::ZipArchive<std::io::Cursor<Vec<u8>>>,
    project_file_name: &'a str,
    sources_folder: &'a str,
}

impl<'a> ZipFsReader<'a> {
    pub fn new(
        bytes: Vec<u8>,
        project_file_name: &'a str,
        sources_folder: &'a str,
    ) -> Result<Self, std::io::Error> {
        let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;

        Ok(Self {
            zip,
            project_file_name,
            sources_folder,
        })
    }
}

impl FsReadAbstraction for ZipFsReader<'_> {
    fn read_manifest_file(&mut self) -> Result<Vec<u8>, std::io::Error> {
        self.zip.by_name(self.project_file_name)?.bytes().collect()
    }
    fn set_source_folder(&mut self, _sources_folder: &str) {}
    fn read_source_file(&mut self, path: &str) -> Result<Vec<u8>, std::io::Error> {
        let path = format!("{}/{}", self.sources_folder, path);
        self.zip.by_name(&path)?.bytes().collect()
    }
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type")]
enum NhProjectHierarchyNodeSerialization {
    Folder {
        uuid: FolderUuid,
        name: String,
        hierarchy: Vec<NhProjectHierarchyNodeSerialization>,
    },
    Diagram {
        uuid: ViewUuid,
    },
    Resource {
        uuid: ResourceUuid,
        name: String,
    },
}

#[derive(Serialize, Deserialize, Debug)]
pub enum ColorHierarchyNodeDTO {
    Folder(uuid::Uuid, String, Vec<ColorHierarchyNodeDTO>),
    Color(uuid::Uuid, String, egui::Color32),
}

#[derive(Serialize, Deserialize, Debug)]
pub struct NhProjectSerialization {
    format_version: String,
    project_meta: ProjectMeta,
    sources_root: String,
    new_diagram_no_counter: usize,
    hierarchy: Vec<NhProjectHierarchyNodeSerialization>,
    controllers: Vec<NhControllerInfo>,
    global_colors_hierarchy: ColorHierarchyNodeDTO,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct NhControllerInfo {
    uuid: ControllerUuid,
    controller_type: String,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct NhEntitySerialization {
    depends_on: Vec<EntityUuid>,
    main: toml::Value,
    other: Vec<toml::Value>,
}

impl NhProjectSerialization {
    pub fn write_to<WA: FsWriteAbstraction>(
        wa: &mut WA,
        project_meta: &ProjectMeta,
        sources_root: &str,
        new_diagram_no_counter: usize,
        hierarchy: &Vec<HierarchyNode>,
        global_colors: &ColorBundle,
        diagram_controllers: &HashMap<ViewUuid, ERef<dyn DiagramController>>,
        resources: &HashMap<ResourceUuid, (String, Vec<u8>)>,
    ) -> Result<(), NhSerializeError> {
        fn ph(
            e: &HierarchyNode,
            d: &HashMap<ResourceUuid, (String, Vec<u8>)>,
        ) -> NhProjectHierarchyNodeSerialization {
            match e {
                HierarchyNode::Folder(uuid, name, children) => {
                    NhProjectHierarchyNodeSerialization::Folder {
                        uuid: *uuid,
                        name: name.to_string(),
                        hierarchy: children.iter().map(|e| ph(e, d)).collect(),
                    }
                }
                HierarchyNode::Diagram(uuid, _c) => {
                    NhProjectHierarchyNodeSerialization::Diagram { uuid: *uuid }
                }
                HierarchyNode::Resource(uuid) => NhProjectHierarchyNodeSerialization::Resource {
                    uuid: *uuid,
                    name: d.get(uuid).unwrap().0.clone(),
                },
            }
        }

        let mut serializer = NhSerializer::new();
        let mut unique_diagram_controllers = HashMap::new();
        for e in diagram_controllers.iter() {
            let r = e.1.read();
            r.serialize_into(&mut serializer)?;
            unique_diagram_controllers.insert(*r.uuid(), r.controller_type().to_owned());
        }
        NhSerializer::write_all(serializer, wa)?;

        for (key, (name, content)) in resources.iter() {
            let path = format_resource_path(key, name);
            wa.write_source_file(&path, content)?;
        }

        fn ch(e: &ColorHierarchyNode, gc: &ColorBundle) -> ColorHierarchyNodeDTO {
            match e {
                ColorHierarchyNode::Folder(uuid, children) => {
                    let f = gc.folders.get(uuid).unwrap();
                    ColorHierarchyNodeDTO::Folder(
                        *uuid,
                        f.clone(),
                        children.iter().map(|e| ch(e, gc)).collect(),
                    )
                }
                ColorHierarchyNode::Color(uuid) => {
                    let c = gc.colors.get(uuid).unwrap();
                    ColorHierarchyNodeDTO::Color(*uuid, c.0.clone(), c.1)
                }
            }
        }
        let global_colors_hierarchy = ch(&global_colors.colors_hierarchy, global_colors);

        let project_serialization = Self {
            format_version: env!("COMMIT_IDENTIFIER").to_owned(),
            project_meta: project_meta.clone(),
            sources_root: sources_root.to_owned(),
            new_diagram_no_counter,
            hierarchy: hierarchy.iter().map(|e| ph(e, resources)).collect(),
            controllers: {
                let mut controllers: Vec<_> = unique_diagram_controllers
                    .into_iter()
                    .map(|e| NhControllerInfo {
                        uuid: e.0,
                        controller_type: e.1,
                    })
                    .collect();
                controllers.sort_by_key(|e| e.uuid);
                controllers
            },
            global_colors_hierarchy,
        };
        wa.write_manifest_file(toml::to_string(&project_serialization)?.as_bytes())?;

        Ok(())
    }

    pub fn project_meta(&self) -> ProjectMeta {
        self.project_meta.clone()
    }
    pub fn new_diagram_no_counter(&self) -> usize {
        self.new_diagram_no_counter
    }
    pub fn global_colors(&self) -> ColorBundle {
        fn ch(
            e: &ColorHierarchyNodeDTO,
            folders: &mut HashMap<uuid::Uuid, String>,
            colors: &mut HashMap<uuid::Uuid, (String, egui::Color32)>,
        ) -> ColorHierarchyNode {
            match e {
                ColorHierarchyNodeDTO::Folder(uuid, name, children) => {
                    folders.insert(*uuid, name.clone());
                    ColorHierarchyNode::Folder(
                        *uuid,
                        children.iter().map(|e| ch(e, folders, colors)).collect(),
                    )
                }
                ColorHierarchyNodeDTO::Color(uuid, name, color) => {
                    colors.insert(*uuid, (name.clone(), *color));
                    ColorHierarchyNode::Color(*uuid)
                }
            }
        }
        let mut folders = HashMap::new();
        let mut colors = HashMap::new();
        let colors_hierarchy = ch(&self.global_colors_hierarchy, &mut folders, &mut colors);

        ColorBundle {
            colors_hierarchy,
            folders,
            colors,
        }
    }

    pub fn deserialize_all(
        &self,
        ra: &mut dyn FsReadAbstraction,
        diagram_deserializers: &HashMap<String, &'static DeserializeControllerF>,
    ) -> Result<
        (
            Vec<HierarchyNode>,
            HashMap<ViewUuid, ERef<dyn DiagramController>>,
            HashMap<ResourceUuid, (String, Vec<u8>)>,
        ),
        NhDeserializeError,
    > {
        ra.set_source_folder(&self.sources_root);
        let mut deserializer = NhDeserializer::new(ra);

        // Load all necessary sources
        fn l(
            e: &NhProjectHierarchyNodeSerialization,
            d: &mut NhDeserializer,
        ) -> Result<(), NhDeserializeError> {
            match e {
                NhProjectHierarchyNodeSerialization::Folder { hierarchy, .. } => {
                    for e in hierarchy {
                        l(e, d)?;
                    }
                    Ok(())
                }
                NhProjectHierarchyNodeSerialization::Diagram { uuid, .. } => {
                    Ok(d.load_sources(EntityUuid::View(*uuid))?)
                }
                NhProjectHierarchyNodeSerialization::Resource { .. } => Ok(()),
            }
        }

        for e in &self.hierarchy {
            l(e, &mut deserializer)?;
        }
        for e in &self.controllers {
            deserializer.load_sources(e.uuid.into())?;
        }

        // Instantiate all entities
        let mut top_level_controllers = HashMap::new();
        for e in &self.controllers {
            let dd = diagram_deserializers
                .get(&e.controller_type)
                .ok_or_else(|| {
                    format!("deserializer for type '{}' not found", e.controller_type)
                })?;
            let controller = dd(e.uuid, &mut deserializer)?;
            let r = controller.read();
            for e in r.view_uuids() {
                top_level_controllers.insert(e, controller.clone());
            }
        }

        fn h(
            e: &NhProjectHierarchyNodeSerialization,
            d: &mut NhDeserializer,
            tlc: &HashMap<ViewUuid, ERef<dyn DiagramController + 'static>>,
            resources: &mut HashMap<ResourceUuid, (String, Vec<u8>)>,
            cds: &HashMap<String, &'static DeserializeControllerF>,
        ) -> Result<HierarchyNode, NhDeserializeError> {
            match e {
                NhProjectHierarchyNodeSerialization::Folder {
                    uuid,
                    name,
                    hierarchy,
                } => Ok(HierarchyNode::Folder(
                    *uuid,
                    name.clone().into(),
                    hierarchy
                        .iter()
                        .map(|e| h(e, d, tlc, resources, cds))
                        .collect::<Result<Vec<_>, NhDeserializeError>>()?,
                )),
                NhProjectHierarchyNodeSerialization::Diagram { uuid } => {
                    let c = tlc
                        .get(uuid)
                        .ok_or_else(|| format!("controller for '{:?}' not found", uuid))?;
                    Ok(HierarchyNode::Diagram(*uuid, c.clone()))
                }
                NhProjectHierarchyNodeSerialization::Resource { uuid, name } => {
                    let path = format_resource_path(uuid, name);
                    let bytes = d.ra.read_source_file(&path)?;
                    resources.insert(*uuid, (name.clone(), bytes));
                    Ok(HierarchyNode::Resource(*uuid))
                }
            }
        }

        let mut hierarchy = Vec::new();
        let mut resources = HashMap::new();

        for e in &self.hierarchy {
            hierarchy.push(h(
                e,
                &mut deserializer,
                &top_level_controllers,
                &mut resources,
                diagram_deserializers,
            )?);
        }

        Ok((hierarchy, top_level_controllers, resources))
    }
}

fn format_resource_path(uuid: &ResourceUuid, name: &str) -> String {
    let mut p = format!("resources/{}", uuid.to_string());
    if let Some(e) = Path::new(&name).extension().and_then(|e| e.to_str()) {
        p.push('.');
        p.push_str(e);
    }
    p
}

pub struct NhSerializer {
    stack: Vec<(
        EntityUuid,
        Vec<EntityUuid>,
        HashMap<EntityUuid, toml::Table>,
    )>,
    all_contained: HashSet<EntityUuid>,
    closed_subsets: HashMap<EntityUuid, (Vec<EntityUuid>, HashMap<EntityUuid, toml::Table>)>,
}

impl NhSerializer {
    pub fn new() -> Self {
        Self {
            stack: Vec::new(),
            all_contained: HashSet::new(),
            closed_subsets: HashMap::new(),
        }
    }

    fn write_all<WA: FsWriteAbstraction>(self, wa: &mut WA) -> Result<(), NhSerializeError> {
        for e in self.closed_subsets {
            let (filename, subset) = match e {
                (u @ EntityUuid::Model(model_uuid), (depends_on, mut e)) => {
                    let main = toml::Value::Table(e.remove(&u).unwrap());
                    let mut models: Vec<_> = e.into_iter().collect();
                    models.sort_by_key(|e| e.0);
                    let subset = NhEntitySerialization {
                        depends_on,
                        main,
                        other: models
                            .into_iter()
                            .map(|e| toml::Value::Table(e.1))
                            .collect(),
                    };
                    (
                        format!("models/{}.nhe", model_uuid.to_string()),
                        toml::to_string(&subset)?,
                    )
                }
                (u @ EntityUuid::View(view_uuid), (depends_on, mut e)) => {
                    let main = toml::Value::Table(e.remove(&u).unwrap());
                    let mut views: Vec<_> = e.into_iter().collect();
                    views.sort_by_key(|e| e.0);
                    let subset = NhEntitySerialization {
                        depends_on,
                        main,
                        other: views.into_iter().map(|e| toml::Value::Table(e.1)).collect(),
                    };
                    (
                        format!("views/{}.nhe", view_uuid.to_string()),
                        toml::to_string(&subset)?,
                    )
                }
                (u @ EntityUuid::Controller(controller_uuid), (depends_on, mut e)) => {
                    let main = toml::Value::Table(e.remove(&u).unwrap());
                    let mut controllers: Vec<_> = e.into_iter().collect();
                    controllers.sort_by_key(|e| e.0);
                    let subset = NhEntitySerialization {
                        depends_on,
                        main,
                        other: controllers
                            .into_iter()
                            .map(|e| toml::Value::Table(e.1))
                            .collect(),
                    };
                    (
                        format!("controllers/{}.nhe", controller_uuid.to_string()),
                        toml::to_string(&subset)?,
                    )
                }
                _ => unreachable!(),
            };

            wa.write_source_file(&filename, subset.as_bytes())?;
        }

        Ok(())
    }
}

impl NhSerializer {
    pub fn contains(&self, uuid: &EntityUuid) -> bool {
        self.all_contained.contains(uuid)
    }

    pub fn open_new_subset(&mut self, uuid: EntityUuid, depends_on: Vec<EntityUuid>) {
        self.stack.push((uuid, depends_on, HashMap::new()));
    }
    pub fn close_last_subset(&mut self) {
        let (uuid, depends_on, subset) = self.stack.pop().unwrap();
        self.closed_subsets.insert(uuid, (depends_on, subset));
    }

    pub fn insert(&mut self, uuid: EntityUuid, data: toml::Table) {
        self.all_contained.insert(uuid);
        self.stack.last_mut().unwrap().2.insert(uuid, data);
    }
}

#[allow(dead_code)]
#[derive(Debug, derive_more::From)]
pub enum NhSerializeError {
    StructureError(String),
    TomlSer(toml::ser::Error),
    IoError(std::io::Error),
}

pub trait NhContextSerialize {
    fn serialize_into(&self, into: &mut NhSerializer) -> Result<(), NhSerializeError>;
}

impl<T> NhContextSerialize for UFOption<T>
where
    T: NhContextSerialize,
{
    fn serialize_into(&self, into: &mut NhSerializer) -> Result<(), NhSerializeError> {
        match self {
            UFOption::None => Ok(()),
            UFOption::Some(e) => e.serialize_into(into),
        }
    }
}

impl<T> NhContextSerialize for Vec<T>
where
    T: NhContextSerialize,
{
    fn serialize_into(&self, into: &mut NhSerializer) -> Result<(), NhSerializeError> {
        for e in self.iter() {
            e.serialize_into(into)?;
        }
        Ok(())
    }
}

impl<T> NhContextSerialize for ERef<T>
where
    T: NhContextSerialize,
{
    fn serialize_into(&self, into: &mut NhSerializer) -> Result<(), NhSerializeError> {
        self.read().serialize_into(into)
    }
}

pub struct NhDeserializer<'a> {
    ra: &'a mut dyn FsReadAbstraction,
    // TODO: this could have been two HashMaps total
    source_models: HashMap<ModelUuid, toml::Table>,
    source_views: HashMap<ViewUuid, toml::Table>,
    source_controllers: HashMap<ControllerUuid, toml::Table>,
    instantiated_models: HashMap<ModelUuid, Box<dyn Any>>,
    instantiated_views: HashMap<ViewUuid, Box<dyn Any>>,
    instantiated_controllers: HashMap<ControllerUuid, Box<dyn Any>>,
}

impl<'a> NhDeserializer<'a> {
    fn new(ra: &'a mut dyn FsReadAbstraction) -> Self {
        Self {
            ra,
            source_models: HashMap::new(),
            source_views: HashMap::new(),
            source_controllers: HashMap::new(),
            instantiated_models: HashMap::new(),
            instantiated_views: HashMap::new(),
            instantiated_controllers: HashMap::new(),
        }
    }
    fn load_sources(&mut self, uuid: EntityUuid) -> Result<(), NhDeserializeError> {
        let mut queue: VecDeque<_> = std::iter::once(uuid).collect();
        // TODO: cycle detection?
        while let Some(uuid) = queue.pop_front() {
            match uuid {
                EntityUuid::Model(model_uuid) => {
                    let path = format!("models/{}.nhe", model_uuid.to_string());
                    let bytes = self.ra.read_source_file(&path)?;
                    let content = str::from_utf8(&bytes)?;
                    let NhEntitySerialization {
                        depends_on,
                        main,
                        other,
                    } = toml::from_str(content).map_err(|e| (e, model_uuid.to_string().into()))?;

                    queue.extend(depends_on);
                    let toml::Value::Table(main_model) = main else {
                        return Err(format!("expected table, found {:?}", main).into());
                    };
                    self.source_models
                        .insert(get_model_uuid(&main_model)?, main_model);
                    for v in other {
                        let toml::Value::Table(t) = v else {
                            return Err(format!("expected table, found {:?}", v).into());
                        };
                        self.source_models.insert(get_model_uuid(&t)?, t);
                    }
                }
                EntityUuid::View(view_uuid) => {
                    let path = format!("views/{}.nhe", view_uuid.to_string());
                    let bytes = self.ra.read_source_file(&path)?;
                    let content = str::from_utf8(&bytes)?;
                    let NhEntitySerialization {
                        depends_on,
                        main,
                        other,
                    } = toml::from_str(content).map_err(|e| (e, view_uuid.to_string().into()))?;

                    queue.extend(depends_on);
                    let toml::Value::Table(main_view) = main else {
                        return Err(format!("expected table, found {:?}", main).into());
                    };
                    self.source_views
                        .insert(get_view_uuid(&main_view)?, main_view);
                    for v in other {
                        let toml::Value::Table(t) = v else {
                            return Err(format!("expected table, found {:?}", v).into());
                        };
                        self.source_views.insert(get_view_uuid(&t)?, t);
                    }
                }
                EntityUuid::Controller(controller_uuid) => {
                    let path = format!("controllers/{}.nhe", controller_uuid.to_string());
                    let bytes = self.ra.read_source_file(&path)?;
                    let content = str::from_utf8(&bytes)?;
                    let NhEntitySerialization {
                        depends_on,
                        main,
                        other,
                    } = toml::from_str(content)
                        .map_err(|e| (e, controller_uuid.to_string().into()))?;

                    queue.extend(depends_on);
                    let toml::Value::Table(main_controller) = main else {
                        return Err(format!("expected table, found {:?}", main).into());
                    };
                    self.source_controllers
                        .insert(get_controller_uuid(&main_controller)?, main_controller);
                    for v in other {
                        let toml::Value::Table(t) = v else {
                            return Err(format!("expected table, found {:?}", v).into());
                        };
                        self.source_controllers.insert(get_controller_uuid(&t)?, t);
                    }
                }
                EntityUuid::Resource(_) | EntityUuid::Folder(_) => {}
            }
        }
        Ok(())
    }
}

pub trait NhDeserializeInstantiator<K> {
    fn get_entity<T>(&mut self, uuid: &K) -> Result<ERef<T>, NhDeserializeError>
    where
        T: NhContextDeserialize + 'static;
}

macro_rules! deserialize_instantiator {
    ($uuid_type:ty, $instantiated:ident, $source:ident) => {
        impl NhDeserializeInstantiator<$uuid_type> for NhDeserializer<'_> {
            fn get_entity<T>(&mut self, uuid: &$uuid_type) -> Result<ERef<T>, NhDeserializeError>
            where
                T: NhContextDeserialize + 'static,
            {
                if let Some(e) = self.$instantiated.get(uuid) {
                    return Ok(e
                        .downcast_ref::<ERef<T>>()
                        .ok_or(NhDeserializeError::StructureError(format!(
                            "element has unexpected type: {:?}",
                            uuid
                        )))?
                        .clone());
                }

                let Some(e) = self
                    .$source
                    .get(uuid)
                    .cloned()
                    .map(|e| toml::Value::Table(e))
                else {
                    return Err(NhDeserializeError::StructureError(format!(
                        "element not found in source: {:?}",
                        uuid
                    )));
                };

                let e = ERef::new(T::deserialize(&e, self)?);
                self.$instantiated.insert(*uuid, Box::new(e.clone()));
                Ok(e)
            }
        }
    };
}

deserialize_instantiator!(ModelUuid, instantiated_models, source_models);
deserialize_instantiator!(ViewUuid, instantiated_views, source_views);
deserialize_instantiator!(ControllerUuid, instantiated_controllers, source_controllers);

#[expect(dead_code)]
#[derive(Debug, derive_more::From)]
pub enum NhDeserializeError {
    StructureError(String),
    UuidError(uuid::Error),
    TomlError(toml::de::Error, Option<String>),
    IoError(std::io::Error),
    Utf8Error(std::str::Utf8Error),
}

pub trait NhContextDeserialize: Sized {
    fn deserialize(
        source: &toml::Value,
        deserializer: &mut NhDeserializer,
    ) -> Result<Self, NhDeserializeError>;
}

impl<T> NhContextDeserialize for UFOption<T>
where
    T: NhContextDeserialize,
{
    fn deserialize(
        source: &toml::Value,
        deserializer: &mut NhDeserializer,
    ) -> Result<Self, NhDeserializeError> {
        #[derive(serde::Deserialize)]
        enum Helper {
            None,
            Some(toml::Value),
        }
        match toml::Value::try_into(source.clone()).map_err(|e| (e, None))? {
            Helper::None => Ok(UFOption::None),
            Helper::Some(v) => Ok(UFOption::Some(T::deserialize(&v, deserializer)?)),
        }
    }
}
impl<T> NhContextDeserialize for Vec<T>
where
    T: NhContextDeserialize,
{
    fn deserialize(
        source: &toml::Value,
        deserializer: &mut NhDeserializer,
    ) -> Result<Self, NhDeserializeError> {
        source
            .as_array()
            .ok_or_else(|| NhDeserializeError::StructureError("expected array".into()))?
            .iter()
            .map(|e| T::deserialize(e, deserializer))
            .collect()
    }
}
impl<T> NhContextDeserialize for ERef<T>
where
    T: NhContextDeserialize + 'static,
{
    fn deserialize(
        source: &toml::Value,
        deserializer: &mut NhDeserializer,
    ) -> Result<Self, NhDeserializeError> {
        let uuid = toml::Value::try_into(source.clone()).map_err(|e| (e, None))?;
        match uuid {
            EntityUuid::Model(uuid) => deserializer.get_entity(&uuid),
            EntityUuid::View(uuid) => deserializer.get_entity(&uuid),
            EntityUuid::Controller(uuid) => deserializer.get_entity(&uuid),
            EntityUuid::Resource(_) | EntityUuid::Folder(_) => {
                Err(NhDeserializeError::StructureError(format!(
                    "requested deserialization of undeserializable entity {:?}",
                    uuid
                )))
            }
        }
    }
}

pub fn get_model_uuid(table: &toml::Table) -> Result<ModelUuid, NhDeserializeError> {
    let v = table.get("uuid").ok_or_else(|| {
        NhDeserializeError::StructureError(format!("missing model uuid: {:?}", table))
    })?;
    let toml::Value::String(s) = v else {
        return Err(NhDeserializeError::StructureError(format!(
            "expected string, found {:?}",
            v
        )));
    };
    Ok(uuid::Uuid::parse_str(s)?.into())
}

pub fn get_view_uuid(table: &toml::Table) -> Result<ViewUuid, NhDeserializeError> {
    let v = table.get("uuid").ok_or_else(|| {
        NhDeserializeError::StructureError(format!("missing view uuid {:?}", table))
    })?;
    let toml::Value::String(s) = v else {
        return Err(NhDeserializeError::StructureError(format!(
            "expected string, found {:?}",
            v
        )));
    };
    Ok(uuid::Uuid::parse_str(s)?.into())
}

pub fn get_controller_uuid(table: &toml::Table) -> Result<ControllerUuid, NhDeserializeError> {
    let v = table.get("uuid").ok_or_else(|| {
        NhDeserializeError::StructureError(format!("missing controller uuid {:?}", table))
    })?;
    let toml::Value::String(s) = v else {
        return Err(NhDeserializeError::StructureError(format!(
            "expected string, found {:?}",
            v
        )));
    };
    Ok(uuid::Uuid::parse_str(s)?.into())
}
