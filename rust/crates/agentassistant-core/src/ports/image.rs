//! 图片接口：判断字节能否解码为图片（签名归属任务单 09）。

/// 图片解码探测。
pub trait ImageProbe: Send + Sync {
    /// 输入：文件或剪贴板里的图片字节。输出：能否解码为图片。
    fn can_decode(&self, bytes: &[u8]) -> bool;
}
