//! 图片接口的 macOS 实现：用 NSBitmapImageRep 判断字节能否解码为图片（任务单 09）。

use agentassistant_core::ports::ImageProbe;
use objc2_app_kit::NSBitmapImageRep;
use objc2_foundation::NSData;

/// AppKit 图片解码探测。
pub struct AppKitImages;

impl ImageProbe for AppKitImages {
    /// 输入：图片字节。输出：AppKit 能否把它解码成位图。
    fn can_decode(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        let data = NSData::with_bytes(bytes);
        NSBitmapImageRep::imageRepWithData(&data).is_some()
    }
}
