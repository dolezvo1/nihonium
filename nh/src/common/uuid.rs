macro_rules! impl_uuid {
    ($struct_name:ty) => {
        impl $struct_name {
            #[allow(dead_code)]
            pub fn now_v7() -> Self {
                Self {
                    inner: uuid::Uuid::now_v7(),
                }
            }

            #[allow(dead_code)]
            pub fn nil() -> Self {
                Self {
                    inner: uuid::Uuid::nil(),
                }
            }

            #[allow(dead_code)]
            pub fn is_nil(&self) -> bool {
                self.inner.is_nil()
            }
        }

        impl From<uuid::Uuid> for $struct_name {
            fn from(value: uuid::Uuid) -> Self {
                Self { inner: value }
            }
        }

        impl std::fmt::Display for $struct_name {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "{}", self.inner)
            }
        }
    };
}

#[derive(
    Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ModelUuid {
    inner: uuid::Uuid,
}

impl_uuid!(ModelUuid);

#[derive(
    Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ViewUuid {
    inner: uuid::Uuid,
}

impl_uuid!(ViewUuid);

#[derive(
    Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ControllerUuid {
    inner: uuid::Uuid,
}

impl_uuid!(ControllerUuid);

#[derive(
    Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct ResourceUuid {
    inner: uuid::Uuid,
}

impl_uuid!(ResourceUuid);

#[derive(
    Clone, Copy, Debug, Hash, PartialOrd, Ord, PartialEq, Eq, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct FolderUuid {
    inner: uuid::Uuid,
}

impl_uuid!(FolderUuid);
