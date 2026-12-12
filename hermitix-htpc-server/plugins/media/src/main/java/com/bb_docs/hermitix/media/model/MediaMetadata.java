package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** 元数据：来自 TMDB / 豆瓣等公共 API 采集 */
public class MediaMetadata {
    private String itemId;
    private Long tmdbId;
    private String doubanId;
    private String titleCn;
    private String titleEn;
    private String overview;
    private String posterUrl;
    private String backdropUrl;
    private String releaseDate;
    private Double rating;
    private String genres;
    private String castNames;
    private String director;
    private String country;
    private Integer runtime;
    private LocalDateTime updatedAt;

    /** V9（第 191 轮）：本地抽取海报对象键（S3 key；NULL=未抽取）。 */
    private String posterKey;

    public MediaMetadata() {
    }

    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public Long getTmdbId() { return tmdbId; }
    public void setTmdbId(Long tmdbId) { this.tmdbId = tmdbId; }
    public String getDoubanId() { return doubanId; }
    public void setDoubanId(String doubanId) { this.doubanId = doubanId; }
    public String getTitleCn() { return titleCn; }
    public void setTitleCn(String titleCn) { this.titleCn = titleCn; }
    public String getTitleEn() { return titleEn; }
    public void setTitleEn(String titleEn) { this.titleEn = titleEn; }
    public String getOverview() { return overview; }
    public void setOverview(String overview) { this.overview = overview; }
    public String getPosterUrl() { return posterUrl; }
    public void setPosterUrl(String posterUrl) { this.posterUrl = posterUrl; }
    public String getBackdropUrl() { return backdropUrl; }
    public void setBackdropUrl(String backdropUrl) { this.backdropUrl = backdropUrl; }
    public String getReleaseDate() { return releaseDate; }
    public void setReleaseDate(String releaseDate) { this.releaseDate = releaseDate; }
    public Double getRating() { return rating; }
    public void setRating(Double rating) { this.rating = rating; }
    public String getGenres() { return genres; }
    public void setGenres(String genres) { this.genres = genres; }
    public String getCastNames() { return castNames; }
    public void setCastNames(String castNames) { this.castNames = castNames; }
    public String getDirector() { return director; }
    public void setDirector(String director) { this.director = director; }
    public String getCountry() { return country; }
    public void setCountry(String country) { this.country = country; }
    public Integer getRuntime() { return runtime; }
    public void setRuntime(Integer runtime) { this.runtime = runtime; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }

    public String getPosterKey() { return posterKey; }
    public void setPosterKey(String posterKey) { this.posterKey = posterKey; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
