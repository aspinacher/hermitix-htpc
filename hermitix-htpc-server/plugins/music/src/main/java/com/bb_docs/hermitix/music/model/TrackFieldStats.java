package com.bb_docs.hermitix.music.model;

/**
 * MUS-02 刮削完整率：曲目字段填充统计（MusicMetadataMapper.trackFieldStats 单行聚合结果）。
 * coreFilled=核心字段全齐（title+专辑归属+艺术家归属+format，扫描链确定性供给的字段）；
 * duration 为 T-MUS-08 增强项（扫描不写入，enrich 路由补全），不计入核心完整率（客户端直链解析兜底为已接受口径）。
 * 空库时 SUM 聚合为 null → 端点层按 0 处理（nz）。
 */
public class TrackFieldStats {
    private Long total;
    private Long coreFilled;
    private Long titleFilled;
    private Long albumFilled;
    private Long artistFilled;
    private Long trackNoFilled;
    private Long formatFilled;
    private Long durationFilled;
    private Long fileSizeFilled;

    public Long getTotal() { return total; }
    public void setTotal(Long total) { this.total = total; }
    public Long getCoreFilled() { return coreFilled; }
    public void setCoreFilled(Long coreFilled) { this.coreFilled = coreFilled; }
    public Long getTitleFilled() { return titleFilled; }
    public void setTitleFilled(Long titleFilled) { this.titleFilled = titleFilled; }
    public Long getAlbumFilled() { return albumFilled; }
    public void setAlbumFilled(Long albumFilled) { this.albumFilled = albumFilled; }
    public Long getArtistFilled() { return artistFilled; }
    public void setArtistFilled(Long artistFilled) { this.artistFilled = artistFilled; }
    public Long getTrackNoFilled() { return trackNoFilled; }
    public void setTrackNoFilled(Long trackNoFilled) { this.trackNoFilled = trackNoFilled; }
    public Long getFormatFilled() { return formatFilled; }
    public void setFormatFilled(Long formatFilled) { this.formatFilled = formatFilled; }
    public Long getDurationFilled() { return durationFilled; }
    public void setDurationFilled(Long durationFilled) { this.durationFilled = durationFilled; }
    public Long getFileSizeFilled() { return fileSizeFilled; }
    public void setFileSizeFilled(Long fileSizeFilled) { this.fileSizeFilled = fileSizeFilled; }
}
