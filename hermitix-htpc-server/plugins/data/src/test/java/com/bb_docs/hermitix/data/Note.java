package com.bb_docs.hermitix.data;

import java.time.Instant;

/**
 * 测试实体：可变 POJO（MyBatis keyProperty 回填需要 setter，record 不适用）。
 * created_at → createdAt 依赖 MyBatis mapUnderscoreToCamelCase。
 */
public class Note {

    private Long id;

    private String title;

    private String body;

    private Instant createdAt;

    public Long getId() {
        return id;
    }

    public void setId(Long id) {
        this.id = id;
    }

    public String getTitle() {
        return title;
    }

    public void setTitle(String title) {
        this.title = title;
    }

    public String getBody() {
        return body;
    }

    public void setBody(String body) {
        this.body = body;
    }

    public Instant getCreatedAt() {
        return createdAt;
    }

    public void setCreatedAt(Instant createdAt) {
        this.createdAt = createdAt;
    }
}
