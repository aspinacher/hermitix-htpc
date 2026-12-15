package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/**
 * MED-25 跳片头片尾标记（条目级，单位秒；可空=未设置）。
 * <p>「跳过」判定由客户端用播放进度 + 本标记计算（有标记：OSD+auto_skip；无标记：客户端手动跳过点记忆），
 * 服务端只存标记。SQL 见同包 mapper/MediaSkipMarkMapper.xml。
 */
public class MediaSkipMark {

    private String itemId;
    private Integer introStart;
    private Integer introEnd;
    private Integer outroStart;
    private Integer outroEnd;
    private LocalDateTime updatedAt;

    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public Integer getIntroStart() { return introStart; }
    public void setIntroStart(Integer introStart) { this.introStart = introStart; }
    public Integer getIntroEnd() { return introEnd; }
    public void setIntroEnd(Integer introEnd) { this.introEnd = introEnd; }
    public Integer getOutroStart() { return outroStart; }
    public void setOutroStart(Integer outroStart) { this.outroStart = outroStart; }
    public Integer getOutroEnd() { return outroEnd; }
    public void setOutroEnd(Integer outroEnd) { this.outroEnd = outroEnd; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}