package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.TranscodeProfileMapper;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * 转码 profile 管理：CRUD + 启动时确保内置 profile 存在。
 *
 * <p>客户端（Web 播放页 / 桌面 / TV）通过 /api/transcode/profiles 管理转码输出：
 * 内置 profile 允许调参（码率/分辨率/帧率），自定义 profile 可增删。
 */
public final class TranscodeProfileService {

    private static final Logger log = LoggerFactory.getLogger(TranscodeProfileService.class);

    private final DataAccess data;

    public TranscodeProfileService(DataAccess data) {
        this.data = data;
        ensureBuiltins();
    }

    /** 启动幂等：内置 profile 缺失才补（V4 迁移已插入；这里是兜底） */
    private void ensureBuiltins() {
        Map<String, TranscodeProfile> defaults = TranscodeTypes.builtins();
        List<TranscodeProfile> existing = data.mapper(TranscodeProfileMapper.class).findAll();
        java.util.Set<String> present = new java.util.HashSet<>();
        for (TranscodeProfile p : existing) {
            present.add(p.getId());
        }
        int added = 0;
        for (TranscodeProfile def : defaults.values()) {
            if (present.contains(def.getId())) {
                continue;
            }
            TranscodeProfile insert = copy(def);
            insert.setCreatedAt(LocalDateTime.now());
            data.mapper(TranscodeProfileMapper.class).insert(insert);
            added++;
        }
        if (added > 0) {
            log.info("补充内置转码 profile {} 个", added);
        }
    }

    public List<TranscodeProfile> list() {
        return data.mapper(TranscodeProfileMapper.class).findAll();
    }

    /** 按 id 或 name 解析（POST /api/transcode 的 profile 参数两者都接受） */
    public TranscodeProfile resolve(String idOrName) {
        if (idOrName == null || idOrName.isBlank()) {
            return null;
        }
        TranscodeProfileMapper m = data.mapper(TranscodeProfileMapper.class);
        TranscodeProfile p = m.findById(idOrName.trim());
        return p != null ? p : m.findByName(idOrName.trim());
    }

    /** 新建自定义 profile；重名返回 null */
    public TranscodeProfile create(String name, String type, String args,
                                   String containerArgs, String outputPath) {
        String normalized = normalizeName(name);
        String validatedType = TranscodeTypes.Type.parse(type).key();
        if (data.mapper(TranscodeProfileMapper.class).findByName(normalized) != null) {
            return null;
        }
        TranscodeProfile p = new TranscodeProfile();
        p.setId(UUID.randomUUID().toString());
        p.setName(normalized);
        p.setType(validatedType);
        p.setArgs(args == null ? "" : args.trim());
        p.setContainerArgs(emptyToNull(containerArgs));
        p.setOutputPath(emptyToNull(outputPath));
        p.setBuiltin(false);
        p.setCreatedAt(LocalDateTime.now());
        data.mapper(TranscodeProfileMapper.class).insert(p);
        log.info("新建转码 profile name={} type={}", normalized, validatedType);
        return p;
    }

    /** 改参（内置也可改码率/分辨率；name/type 不允许改） */
    public boolean update(String id, String args, String containerArgs, String outputPath) {
        TranscodeProfile p = data.mapper(TranscodeProfileMapper.class).findById(id);
        if (p == null) {
            return false;
        }
        if (p.isBuiltin()) {
            // 内置只允许调 args（码率参数），防止把内置改成不一致的输出模板
            return data.mapper(TranscodeProfileMapper.class)
                    .updateBuiltinTuning(id, p.getName(), args) == 1;
        }
        TranscodeProfile patch = new TranscodeProfile();
        patch.setId(id);
        patch.setName(p.getName());
        patch.setArgs(args);
        patch.setContainerArgs(emptyToNull(containerArgs));
        patch.setOutputPath(emptyToNull(outputPath));
        return data.mapper(TranscodeProfileMapper.class).update(patch) == 1;
    }

    /** 删除自定义 profile；内置拒绝 */
    public boolean delete(String id) {
        if (data.mapper(TranscodeProfileMapper.class).isBuiltin(id) > 0) {
            return false;
        }
        return data.mapper(TranscodeProfileMapper.class).deleteById(id) == 1;
    }

    private static TranscodeProfile copy(TranscodeProfile src) {
        TranscodeProfile p = new TranscodeProfile();
        p.setId(src.getId());
        p.setName(src.getName());
        p.setType(src.getType());
        p.setArgs(src.getArgs());
        p.setContainerArgs(src.getContainerArgs());
        p.setOutputPath(src.getOutputPath());
        p.setVariants(src.getVariants());
        p.setBuiltin(src.isBuiltin());
        return p;
    }

    private static String normalizeName(String name) {
        if (name == null || name.isBlank()) {
            throw new IllegalArgumentException("profile 名不能为空");
        }
        String n = name.trim().toLowerCase(Locale.ROOT);
        if (!n.matches("[a-z0-9][a-z0-9_.-]{0,62}")) {
            throw new IllegalArgumentException("profile 名只能含小写字母/数字/._-，且以字母或数字开头");
        }
        return n;
    }

    private static String emptyToNull(String s) {
        if (s == null || s.isBlank()) {
            return null;
        }
        return s.trim();
    }
}
