use objc2::rc::Retained;
use objc2_app_kit::NSView;

pub mod csv;
pub mod json;
pub mod markdown;

pub struct Preview {
    pub view: Retained<NSView>,
    pub _owner: Box<dyn std::any::Any>,
}
