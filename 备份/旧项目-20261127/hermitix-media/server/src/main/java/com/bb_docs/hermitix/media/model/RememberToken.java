package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** Remember Me 长效登录凭证 */
public class RememberToken {
    private String id;
    private String userId;
    private String selector;   // 明文查找用
    private String validator;  // BCrypt 哈希验证器
    private LocalDateTime expiresAt;
    private LocalDateTime createdAt;

    public RememberToken() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getSelector() { return selector; }
    public void setSelector(String selector) { this.selector = selector; }
    public String getValidator() { return validator; }
    public void setValidator(String validator) { this.validator = validator; }
    public LocalDateTime getExpiresAt() { return expiresAt; }
    public void setExpiresAt(LocalDateTime expiresAt) { this.expiresAt = expiresAt; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}