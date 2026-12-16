package com.bb_docs.hermitix.parental.model;

import java.time.LocalDateTime;

/** parental_audit 行（治理审计：policy_update/policy_delete/pin_set/pin_verify_ok/pin_verify_fail/extension_grant/rating_set）。 */
public class ParentalAuditEvent {

    private Long id;
    private String childUserId;
    private String actorUserId;
    private String action;
    private String detailJson;
    private LocalDateTime occurredAt;

    public Long getId() { return id; }
    public void setId(Long id) { this.id = id; }
    public String getChildUserId() { return childUserId; }
    public void setChildUserId(String childUserId) { this.childUserId = childUserId; }
    public String getActorUserId() { return actorUserId; }
    public void setActorUserId(String actorUserId) { this.actorUserId = actorUserId; }
    public String getAction() { return action; }
    public void setAction(String action) { this.action = action; }
    public String getDetailJson() { return detailJson; }
    public void setDetailJson(String detailJson) { this.detailJson = detailJson; }
    public LocalDateTime getOccurredAt() { return occurredAt; }
    public void setOccurredAt(LocalDateTime occurredAt) { this.occurredAt = occurredAt; }
}
