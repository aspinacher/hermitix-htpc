package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** 媒体条目：对应对象存储中一个视频文件 */
public class MediaItem {
    private String id;
    private String userId;
    private String libraryId;
    private String categoryId;
    private String objectKey;
    private String filePath;
    private Long fileSize;
    private Integer duration;
    private String codecVideo;
    private String codecAudio;
    private Integer width;
    private Integer height;
    private Integer bitrate;
    private String hashMd5;
    private String titleRaw;
    private LocalDateTime createdAt;

    public MediaItem() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getLibraryId() { return libraryId; }
    public void setLibraryId(String libraryId) { this.libraryId = libraryId; }
    public String getCategoryId() { return categoryId; }
    public void setCategoryId(String categoryId) { this.categoryId = categoryId; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public String getFilePath() { return filePath; }
    public void setFilePath(String filePath) { this.filePath = filePath; }
    public Long getFileSize() { return fileSize; }
    public void setFileSize(Long fileSize) { this.fileSize = fileSize; }
    public Integer getDuration() { return duration; }
    public void setDuration(Integer duration) { this.duration = duration; }
    public String getCodecVideo() { return codecVideo; }
    public void setCodecVideo(String codecVideo) { this.codecVideo = codecVideo; }
    public String getCodecAudio() { return codecAudio; }
    public void setCodecAudio(String codecAudio) { this.codecAudio = codecAudio; }
    public Integer getWidth() { return width; }
    public void setWidth(Integer width) { this.width = width; }
    public Integer getHeight() { return height; }
    public void setHeight(Integer height) { this.height = height; }
    public Integer getBitrate() { return bitrate; }
    public void setBitrate(Integer bitrate) { this.bitrate = bitrate; }
    public String getHashMd5() { return hashMd5; }
    public void setHashMd5(String hashMd5) { this.hashMd5 = hashMd5; }
    public String getTitleRaw() { return titleRaw; }
    public void setTitleRaw(String titleRaw) { this.titleRaw = titleRaw; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}
