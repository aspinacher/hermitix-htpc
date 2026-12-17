package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** 转码任务 */
public class TranscodeTask {
    public static final String PENDING = "pending";
    public static final String RUNNING = "running";
    public static final String DONE = "done";
    public static final String FAILED = "failed";
    /** Q-P24: cancelled by explicit user request (distinct from failed=deleted cascade). */
    public static final String CANCELLED = "cancelled";

    private String id;
    private String userId;
    private String itemId;
    private String profile;
    /** 路径A 音轨派生：源音轨序号（ffmpeg -map 0:a:<n> 的 n）；null=普通转码（V14 迁移列）。 */
    private Integer audioTrackIndex;
    private String status;
    private Integer progress;
    private String outputKey;
    private String errorMsg;
    private LocalDateTime createdAt;
    private LocalDateTime finishedAt;

    public TranscodeTask() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public String getProfile() { return profile; }
    public void setProfile(String profile) { this.profile = profile; }
    public Integer getAudioTrackIndex() { return audioTrackIndex; }
    public void setAudioTrackIndex(Integer audioTrackIndex) { this.audioTrackIndex = audioTrackIndex; }
    public String getStatus() { return status; }
    public void setStatus(String status) { this.status = status; }
    public Integer getProgress() { return progress; }
    public void setProgress(Integer progress) { this.progress = progress; }
    public String getOutputKey() { return outputKey; }
    public void setOutputKey(String outputKey) { this.outputKey = outputKey; }
    public String getErrorMsg() { return errorMsg; }
    public void setErrorMsg(String errorMsg) { this.errorMsg = errorMsg; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getFinishedAt() { return finishedAt; }
    public void setFinishedAt(LocalDateTime finishedAt) { this.finishedAt = finishedAt; }
}
