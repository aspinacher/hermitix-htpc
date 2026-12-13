package com.bb_docs.hermitix.docs.model;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;

/**
 * V3 标签实体（第 184 轮·IA 各域多级分类 docs 域）：多级标签树节点。
 * parentId 为空 = 顶级（旧扁平字符串标签迁移后全部为顶级，保兼容）。
 */
public class DocTag {

    private String id;
    private String userId;
    private String name;
    private String parentId;
    private LocalDateTime createdAt;

    /** 第235轮：标签节点绑定的对象存储（可空=域默认）。 */
    private String storageProfileId;
    private String storagePrefix;

    public String getStorageProfileId() { return storageProfileId; }
    public void setStorageProfileId(String v) { this.storageProfileId = v; }
    public String getStoragePrefix() { return storagePrefix; }
    public void setStoragePrefix(String v) { this.storagePrefix = v; }
    /** 树形响应用子标签列表（不落库；树端点填充后序列化）。 */
    private final List<DocTag> children = new ArrayList<>();

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getParentId() { return parentId; }
    public void setParentId(String parentId) { this.parentId = parentId; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public List<DocTag> getChildren() { return children; }
}
