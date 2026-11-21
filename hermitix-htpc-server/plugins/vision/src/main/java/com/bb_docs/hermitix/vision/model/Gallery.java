package com.bb_docs.hermitix.vision.model;

/** Gallery：图库（权限容器 + 父文件夹，v2 物理联动见 docs/04）；myRole 为列表查询带出的当前用户角色。 */
public class Gallery {
    private String id;
    private String ownerId;
    private String name;
    private String prefix;
    private java.time.LocalDateTime createdAt;
    private String myRole;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getOwnerId() { return ownerId; }
    public void setOwnerId(String ownerId) { this.ownerId = ownerId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getPrefix() { return prefix; }
    public void setPrefix(String prefix) { this.prefix = prefix; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
    public String getMyRole() { return myRole; }
    public void setMyRole(String myRole) { this.myRole = myRole; }
}
