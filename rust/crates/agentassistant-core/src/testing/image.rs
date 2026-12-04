//! 假图片接口：以 PNG 文件签名判定能否解码（任务单 09 可扩充）。

use crate::ports::ImageProbe;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// 假图片探测：字节以 PNG 签名开头即视为图片。
#[derive(Debug, Default)]
pub struct FakeImages {}

impl ImageProbe for FakeImages {
    fn can_decode(&self, bytes: &[u8]) -> bool {
        bytes.starts_with(PNG_SIGNATURE)
    }
}
