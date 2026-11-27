package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.db.MyBatisFactory;
import com.bb_docs.hermitix.media.db.mapper.TranscodeProfileMapper;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import org.apache.ibatis.session.SqlSession;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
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

    private final MyBatisFactory db;

    public TranscodeProfileService(MyBatisFactory db) {
        this.db = db;
        ensureBuiltins();
    }

    /** 启动幂等：内置 profile 缺失才补（V4 迁移已插入；这里是兜底） */
    private void ensureBuiltins() {
        Map<String, TranscodeProfile> defaults = defaultProfiles();
        List<TranscodeProfile> existing = db.query(s -> s.getMapper(TranscodeProfileMapper.class).findAll());
        Map<String, TranscodeProfile> byId = new LinkedHashMap<>();
        for (TranscodeProfile p : existing) {
            byId.put(p.getId(), p);
        }
        int added = 0;
        for (TranscodeProfile def : defaults.values()) {
            if (byId.containsKey(def.getId())) {
                continue;
            }
            db.tx(s -> s.getMapper(TranscodeProfileMapper.class).insert(def));
            added++;
        }
        if (added > 0) {
            log.info("补充内置转码 profile {} 个", added);
        }
    }

    /** 内置 profile 定义（与 V4 迁移保持一致） */
    private static Map<String, TranscodeProfile> defaultProfiles() {
        Map<String, TranscodeProfile> m = new LinkedHashMap<>();
        m.put("faststart", profile("faststart", "mp4", "-c copy -movflags +faststart", null, "output.mp4", null));
        m.put("hls_1080", profile("hls_1080", "hls", "-vf scale=-2:1080 -c:v libx264 -b:v 4M -c:a aac -b:a 128k", null, "index.m3u8", null));
        m.put("hls_720", profile("hls_720", "hls", "-vf scale=-2:720 -c:v libx264 -b:v 2M -c:a aac -b:a 128k", null, "index.m3u8", null));
        m.put("hls_480", profile("hls_480", "hls", "-vf scale=-2:480 -c:v libx264 -b:v 1M -c:a aac -b:a 96k", null, "index.m3u8", null));
        m.put("hls_360", profile("hls_360", "hls", "-vf scale=-2:360 -c:v libx264 -b:v 800k -c:a aac -b:a 64k", null, "index.m3u8", null));
        m.put("hls_240", profile("hls_240", "hls", "-vf scale=-2:240 -c:v libx264 -b:v 400k -c:a aac -b:a 64k", null, "index.m3u8", null));
        m.put("adaptive", profile("adaptive", "hls", null, null, "master.m3u8", "hls_480,hls_360,hls_240"));
        m.put("thumb", profile("thumb", "frames", "-vf select='not(mod(n,300))',scale=320:-1 -vsync vfr", null, "frames/%04d.jpg", null));
        return m;
    }

    private static TranscodeProfile profile(String id, String type, String args,
                                            String containerArgs, String output, String variants) {
        TranscodeProfile p = new TranscodeProfile();
        p.setId(id);
        p.setName(id);
        p.setType(type);
        p.setArgs(args);
        p.setContainerArgs(containerArgs);
        p.setOutputPath(output);
        p.setVariants(variants);
        p.setBuiltin(true);
        p.setCreatedAt(LocalDateTime.now());
        return p;
    }

    public List<TranscodeProfile> list() {
        return db.query(s -> s.getMapper(TranscodeProfileMapper.class).findAll());
    }

    /** 按 id 或 name 解析（POST /api/transcode 的 profile 参数两者都接受） */
    public TranscodeProfile resolve(String idOrName) {
        if (idOrName == null || idOrName.isBlank()) {
            return null;
        }
        return db.query(s -> {
            TranscodeProfileMapper m = s.getMapper(TranscodeProfileMapper.class);
            TranscodeProfile p = m.findById(idOrName.trim());
            return p != null ? p : m.findByName(idOrName.trim());
        });
    }

    /** 新建自定义 profile；重名返回 null */
    public TranscodeProfile create(String name, String type, String args,
                                   String containerArgs, String outputPath) {
        String normalized = normalizeName(name);
        String validatedType = TranscodeProfiles.Type.parse(type).key();
        if (db.query(s -> s.getMapper(TranscodeProfileMapper.class).findByName(normalized)) != null) {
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
        db.tx(s -> s.getMapper(TranscodeProfileMapper.class).insert(p));
        log.info("新建转码 profile name={} type={}", normalized, validatedType);
        return p;
    }

    /** 改参（内置也可改码率/分辨率；name/type 不允许改） */
    public boolean update(String id, String args, String containerArgs, String outputPath) {
        TranscodeProfile p = db.query(s -> s.getMapper(TranscodeProfileMapper.class).findById(id));
        if (p == null) {
            return false;
        }
        if (p.isBuiltin()) {
            // 内置只允许调 args（版本参数），防止把内置改成不一致的输出模板
            return db.txReturning(s -> s.getMapper(TranscodeProfileMapper.class)
                    .updateBuiltinTuning(id, p.getName(), args)) == 1;
        }
        TranscodeProfile patch = new TranscodeProfile();
        patch.setId(id);
        patch.setName(p.getName());
        patch.setArgs(args);
        patch.setContainerArgs(emptyToNull(containerArgs));
        patch.setOutputPath(emptyToNull(outputPath));
        return db.txReturning(s -> s.getMapper(TranscodeProfileMapper.class).update(patch)) == 1;
    }

    /** 删除自定义 profile；内置拒绝 */
    public boolean delete(String id) {
        if (db.query(s -> s.getMapper(TranscodeProfileMapper.class).isBuiltin(id)) > 0) {
            return false;
        }
        return db.txReturning(s -> s.getMapper(TranscodeProfileMapper.class).deleteById(id)) == 1;
    }

    private static String normalizeName(String name) {
        if (name == null || name.isBlank()) {
            throw new IllegalArgumentException("profile 名不能为空");
        }
        String n = name.trim().toLowerCase(Locale.ROOT);
        if (!n.matches("[a-z0-9][a-z0-9_.\\-]{0,62}")) {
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

    private TranscodeProfileService() {
        this(null);
    }
}