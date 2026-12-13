package com.bb_docs.hermitix.taxonomy.model;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;

public class TaxNode {
    private String id;
    private String dimensionId;
    private String parentId;
    private String name;
    private Integer sort;
    private LocalDateTime createdAt;
    private final List<TaxNode> children = new ArrayList<>();

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getDimensionId() { return dimensionId; }
    public void setDimensionId(String dimensionId) { this.dimensionId = dimensionId; }
    public String getParentId() { return parentId; }
    public void setParentId(String parentId) { this.parentId = parentId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public Integer getSort() { return sort; }
    public void setSort(Integer sort) { this.sort = sort; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public List<TaxNode> getChildren() { return children; }
}
