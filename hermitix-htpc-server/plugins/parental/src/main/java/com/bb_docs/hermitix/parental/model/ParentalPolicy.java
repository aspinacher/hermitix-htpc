package com.bb_docs.hermitix.parental.model;

import java.time.LocalDateTime;

/** parental_policy 行（每儿童一条策略；分册1 §2.3 终稿 DDL）。
 * enabled 用 Integer 承载 TINYINT（learn V5:9,64 同款口径）；pin_* 四列=PIN 限流落库（批准提案③）。 */
public class ParentalPolicy {

    private String childUserId;
    private Integer enabled;
    private Integer dailyLimitMinutes;
    private Integer extensionMinutes;
    private String windowsJson;
    private String allowedDomainsJson;
    private Integer maxAgeRating;
    private String pinHash;
    private LocalDateTime pinUpdatedAt;
    private Integer pinFailCount;
    private LocalDateTime pinLockedUntil;
    private Integer rev;
    private LocalDateTime updatedAt;

    public String getChildUserId() { return childUserId; }
    public void setChildUserId(String childUserId) { this.childUserId = childUserId; }
    public Integer getEnabled() { return enabled; }
    public void setEnabled(Integer enabled) { this.enabled = enabled; }
    public Integer getDailyLimitMinutes() { return dailyLimitMinutes; }
    public void setDailyLimitMinutes(Integer dailyLimitMinutes) { this.dailyLimitMinutes = dailyLimitMinutes; }
    public Integer getExtensionMinutes() { return extensionMinutes; }
    public void setExtensionMinutes(Integer extensionMinutes) { this.extensionMinutes = extensionMinutes; }
    public String getWindowsJson() { return windowsJson; }
    public void setWindowsJson(String windowsJson) { this.windowsJson = windowsJson; }
    public String getAllowedDomainsJson() { return allowedDomainsJson; }
    public void setAllowedDomainsJson(String allowedDomainsJson) { this.allowedDomainsJson = allowedDomainsJson; }
    public Integer getMaxAgeRating() { return maxAgeRating; }
    public void setMaxAgeRating(Integer maxAgeRating) { this.maxAgeRating = maxAgeRating; }
    public String getPinHash() { return pinHash; }
    public void setPinHash(String pinHash) { this.pinHash = pinHash; }
    public LocalDateTime getPinUpdatedAt() { return pinUpdatedAt; }
    public void setPinUpdatedAt(LocalDateTime pinUpdatedAt) { this.pinUpdatedAt = pinUpdatedAt; }
    public Integer getPinFailCount() { return pinFailCount; }
    public void setPinFailCount(Integer pinFailCount) { this.pinFailCount = pinFailCount; }
    public LocalDateTime getPinLockedUntil() { return pinLockedUntil; }
    public void setPinLockedUntil(LocalDateTime pinLockedUntil) { this.pinLockedUntil = pinLockedUntil; }
    public Integer getRev() { return rev; }
    public void setRev(Integer rev) { this.rev = rev; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
