//! slideshow（M4-c，vision-lib-worker 施工）：幻灯片放映=沉浸放映+歌词式解说+配置抽屉。
//! 页面 vision.slideshow｜功能点 VIS-16（M3 出口项，Q7 已终签）｜COM-14 屏保复用（只读子集）。
//! 契约锚点：captions 端点服务端缺失（T-VIS-05，04 §1.5 已显式接受兜底）——解说文本由
//! photo 详情的 description/annotations 拼接；范围六入口+范围快照确认；配置 10 项写回 config。
//! 放映状态机为纯本地编排（无服务端端点）；断连降级由调用方经 VisionError 归一处理。
