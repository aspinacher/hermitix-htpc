package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/**
 * MED-14 音轨：多音轨条目的音轨登记（容器探测自动登记为本批范围外，见契约说明；当前 source 恒 manual）。
 * <p>SQL 见同包 mapper/MediaAudioTrackMapper.xml。
 */
public class MediaAudioTrack {

    private String id;
    private String itemId;
    /** 容器内音轨序号（可空=未标注；选择语义以 id 为准）。 */
    private Integer trackIndex;
    private String codec;
    /** BCP-47 语言标签，可空。 */
    private String language;
    private String label;
    private Integer channels;
    private Boolean isDefault;
    /** manual=人工登记；probe=容器探测自动登记（预留，本批未实现）。 */
    private String source;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public Integer getTrackIndex() { return trackIndex; }
    public void setTrackIndex(Integer trackIndex) { this.trackIndex = trackIndex; }
    public String getCodec() { return codec; }
    public void setCodec(String codec) { this.codec = codec; }
    public String getLanguage() { return language; }
    public void setLanguage(String language) { this.language = language; }
    public String getLabel() { return label; }
    public void setLabel(String label) { this.label = label; }
    public Integer getChannels() { return channels; }
    public void setChannels(Integer channels) { this.channels = channels; }
    public Boolean getIsDefault() { return isDefault; }
    public void setIsDefault(Boolean isDefault) { this.isDefault = isDefault; }
    public String getSource() { return source; }
    public void setSource(String source) { this.source = source; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}