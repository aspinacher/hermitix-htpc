package com.bb_docs.hermitix.music.model;

/**
 * MUS-02 刮削完整率：艺术家/专辑层级填充统计（请求者可见集，经 music_track EXISTS 派生，SEC-02 同口径）。
 * nameFilled=名称非空；parentLinked=上级归属可解析（专辑→艺术家；艺术家层级该列恒 0 不输出）；
 * completeFilled=名称与上级归属皆齐（FM-MUS-02「曲目/专辑/艺人完整率」的层级度量）。
 */
public class EntityLinkStats {
    private Long total;
    private Long nameFilled;
    private Long parentLinked;
    private Long completeFilled;

    public Long getTotal() { return total; }
    public void setTotal(Long total) { this.total = total; }
    public Long getNameFilled() { return nameFilled; }
    public void setNameFilled(Long nameFilled) { this.nameFilled = nameFilled; }
    public Long getParentLinked() { return parentLinked; }
    public void setParentLinked(Long parentLinked) { this.parentLinked = parentLinked; }
    public Long getCompleteFilled() { return completeFilled; }
    public void setCompleteFilled(Long completeFilled) { this.completeFilled = completeFilled; }
}
