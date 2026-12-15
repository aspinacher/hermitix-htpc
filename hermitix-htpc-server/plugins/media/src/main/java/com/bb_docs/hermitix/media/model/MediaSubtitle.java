package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/**
 * MED-13 字幕：条目关联字幕（外挂上传 .srt/.vtt/.ass；embedded=true 为内嵌软字幕提取登记）。
 * <p>SQL 见同包 mapper/MediaSubtitleMapper.xml。
 */
public class MediaSubtitle {

    private String id;
    private String itemId;
    private String userId;
    private String objectKey;
    /** srt | vtt | ass（小写）。 */
    private String format;
    private String label;
    /** BCP-47 语言标签（如 zh-CN），可空=未标注。 */
    private String lang;
    /** true=容器内嵌软字幕提取；false=外挂上传。 */
    private Boolean embedded;
    /** 内嵌字幕的来源流序号（ffprobe/ffmpeg 口径），外挂为 null。 */
    private Integer sourceTrackIndex;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public String getLabel() { return label; }
    public void setLabel(String label) { this.label = label; }
    public String getLang() { return lang; }
    public void setLang(String lang) { this.lang = lang; }
    public Boolean getEmbedded() { return embedded; }
    public void setEmbedded(Boolean embedded) { this.embedded = embedded; }
    public Integer getSourceTrackIndex() { return sourceTrackIndex; }
    public void setSourceTrackIndex(Integer sourceTrackIndex) { this.sourceTrackIndex = sourceTrackIndex; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}