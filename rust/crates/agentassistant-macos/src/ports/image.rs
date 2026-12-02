//! 图片接口的 macOS 实现（任务单 09 用 NSBitmapImageRep 实现；此前一律判定为不可解码）。

use agentassistant_core::ports::ImageProbe;

/// AppKit 图片解码探测。
pub struct AppKitImages;

impl ImageProbe for AppKitImages {
    fn can_decode(&self, _bytes: &[u8]) -> bool {
        false
    }
}
