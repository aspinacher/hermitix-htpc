package com.bb_docs.hermitix.media.model;

/** 自定义分类（支持多级树） */
public class Category {
    private String id;
    private String parentId;
    private String name;
    private String icon;
    private Integer sort;
    /** 分类下媒体条目数（findAll 计数子查询；findById/findChildren 不带） */
    private Integer itemCount;

    public Category() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getParentId() { return parentId; }
    public void setParentId(String parentId) { this.parentId = parentId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getIcon() { return icon; }
    public void setIcon(String icon) { this.icon = icon; }
    public Integer getSort() { return sort; }
    public void setSort(Integer sort) { this.sort = sort; }
    public Integer getItemCount() { return itemCount; }
    public void setItemCount(Integer itemCount) { this.itemCount = itemCount; }
}
