package com.bb_docs.hermitix.parental.model;

import java.time.LocalDate;
import java.time.LocalDateTime;

/** parental_usage_daily 行（批准提案①：仅域级秒数，无 per-item；保留期 90 天=查询/清理口径）。 */
public class ParentalUsageDaily {

    private String id;
    private String childUserId;
    private LocalDate usageDate;
    private String domain;
    private Integer seconds;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getChildUserId() { return childUserId; }
    public void setChildUserId(String childUserId) { this.childUserId = childUserId; }
    public LocalDate getUsageDate() { return usageDate; }
    public void setUsageDate(LocalDate usageDate) { this.usageDate = usageDate; }
    public String getDomain() { return domain; }
    public void setDomain(String domain) { this.domain = domain; }
    public Integer getSeconds() { return seconds; }
    public void setSeconds(Integer seconds) { this.seconds = seconds; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
