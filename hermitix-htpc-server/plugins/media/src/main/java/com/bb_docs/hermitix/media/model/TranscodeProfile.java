package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;

/** 转码 profile（客户端可配置的转码输出定义，对应 transcode_profile 表） */
public class TranscodeProfile {
    private String id;
    private String name;
    private String type;
    private String args;
    private String containerArgs;
    private String outputPath;
    private String variants;
    private boolean builtin;
    private LocalDateTime createdAt;

    public TranscodeProfile() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getType() { return type; }
    public void setType(String type) { this.type = type; }
    public String getArgs() { return args; }
    public void setArgs(String args) { this.args = args; }
    public String getContainerArgs() { return containerArgs; }
    public void setContainerArgs(String containerArgs) { this.containerArgs = containerArgs; }
    public String getOutputPath() { return outputPath; }
    public void setOutputPath(String outputPath) { this.outputPath = outputPath; }
    public String getVariants() { return variants; }
    public void setVariants(String variants) { this.variants = variants; }
    public boolean isBuiltin() { return builtin; }
    public void setBuiltin(boolean builtin) { this.builtin = builtin; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }

    /** variants 拆成子 profile 名列表；非 profile 组返回空列表 */
    public List<String> variantNames() {
        if (variants == null || variants.isBlank()) {
            return List.of();
        }
        List<String> out = new ArrayList<>();
        for (String s : variants.split(",")) {
            String t = s.trim();
            if (!t.isEmpty()) {
                out.add(t);
            }
        }
        return out;
    }
}
