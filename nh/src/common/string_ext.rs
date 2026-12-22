use std::sync::Arc;

pub trait StringExt {
    fn to_arc(self) -> Arc<str>;
}

impl StringExt for &str {
    fn to_arc(self) -> Arc<str> {
        Arc::from(self)
    }
}

impl StringExt for &Arc<str> {
    fn to_arc(self) -> Arc<str> {
        self.clone()
    }
}
