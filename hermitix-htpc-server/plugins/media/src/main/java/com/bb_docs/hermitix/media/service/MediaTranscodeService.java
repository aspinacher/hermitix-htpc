package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * 转码执行器（FP-M06）：ffmpeg 进程池 + 任务持久化 + 产物回传 S3。
 * <ul>
 *   <li>提交即持久化（pending），虚拟线程异步执行，任务状态可查；</li>
 *   <li>输入用 S3 预签名直链（ffmpeg 直读），输出落临时目录后整目录回传 transcode/{itemId}/{profile}/；</li>
 *   <li>hls 类型产出 master.m3u8（分片参数由 profile.containerArgs 提供），其余类型单文件。</li>
 * </ul>
 */
public final class MediaTranscodeService implements AutoCloseable {

    private static final Logger LOG = LoggerFactory.getLogger(MediaTranscodeService.class);

    private final DataAccess data;
    private final MediaPluginConfig cfg;
    private final MediaStorage storage;
    private final TranscodeProfileService profiles;
    private final ExecutorService workers;
    private final Path workdir;

    public MediaTranscodeService(DataAccess data, MediaPluginConfig cfg, MediaStorage storage,
            TranscodeProfileService profiles) {
        this.data = data;
        this.cfg = cfg;
        this.storage = storage;
        this.profiles = profiles;
        this.workers = Executors.newVirtualThreadPerTaskExecutor();
        this.workdir = Path.of(cfg.transcodeWorkdir());
    }

    /** 持久化任务并投递执行（由端点在 201 后调用）。 */
    public TranscodeTask submit(String userId, String itemId, String profileIdOrName) {
        TranscodeProfile profile = profiles.resolve(profileIdOrName);
        if (profile == null) {
            throw new IllegalStateException("转码 profile 不存在: " + profileIdOrName);
        }
        TranscodeTask task = new TranscodeTask();
        task.setId(UUID.randomUUID().toString());
        task.setUserId(userId);
        task.setItemId(itemId);
        task.setProfile(profile.getName());
        task.setStatus(TranscodeTask.PENDING);
        data.mapper(TranscodeMapper.class).insert(task);
        workers.submit(() -> run(task.getId()));
        return task;
    }

    private void run(String taskId) {
        TranscodeMapper mapper = data.mapper(TranscodeMapper.class);
        mapper.claim(taskId);
        TranscodeTask task = mapper.findById(taskId);
        if (task == null) {
            return;
        }
        Path outDir = workdir.resolve(taskId);
        try {
            Files.createDirectories(outDir);
            MediaItem item = data.mapper(MediaItemMapper.class).findById(task.getItemId());
            if (item == null) {
                throw new IllegalStateException("媒体条目不存在: " + task.getItemId());
            }
            TranscodeProfile profile = profiles.resolve(task.getProfile());
            List<String> cmd = buildFfmpegCommand(storage.presignGet(item.getObjectKey()), profile, outDir);
            LOG.info("转码开始 task={} profile={} cmd={}", taskId, profile.getName(), String.join(" ", cmd));
            Process process = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            try (BufferedReader reader = new BufferedReader(new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = reader.readLine()) != null) {
                    LOG.debug("ffmpeg[{}] {}", taskId, line);
                }
            }
            int code = process.waitFor();
            if (code != 0) {
                throw new IllegalStateException("ffmpeg 退出码 " + code);
            }
            String outputPrefix = "transcode/" + task.getItemId() + "/" + profile.getName() + "/";
            for (Path file : listFiles(outDir)) {
                storage.upload(outputPrefix + file.getFileName(), file, Files.size(file));
            }
            task.setStatus(TranscodeTask.DONE);
            task.setProgress(100);
            task.setOutputKey(outputPrefix + outputName(profile));
            mapper.updateResult(task);
            LOG.info("转码完成 task={} output={}", taskId, task.getOutputKey());
        } catch (Exception failure) {
            task.setStatus(TranscodeTask.FAILED);
            task.setErrorMsg(String.valueOf(failure.getMessage()).substring(0, Math.min(500, String.valueOf(failure.getMessage()).length())));
            mapper.updateResult(task);
            LOG.warn("转码失败 task={} err={}", taskId, failure.toString());
        }
    }

    private static List<String> buildFfmpegCommand(String inputUrl, TranscodeProfile profile, Path outDir) {
        List<String> cmd = new ArrayList<>();
        cmd.add("ffmpeg");
        cmd.add("-y");
        cmd.add("-i");
        cmd.add(inputUrl);
        cmd.addAll(split(profile.getArgs()));
        cmd.addAll(split(profile.getContainerArgs()));
        cmd.add(outDir.resolve(outputName(profile)).toString());
        return cmd;
    }

    private static String outputName(TranscodeProfile profile) {
        return "hls".equalsIgnoreCase(profile.getType()) ? "master.m3u8" : "output.mp4";
    }

    private static List<String> split(String raw) {
        List<String> out = new ArrayList<>();
        if (raw == null || raw.isBlank()) {
            return out;
        }
        for (String token : raw.trim().split("\s+")) {
            if (!token.isEmpty()) {
                out.add(token);
            }
        }
        return out;
    }

    private static List<Path> listFiles(Path dir) throws java.io.IOException {
        try (var stream = Files.walk(dir)) {
            return stream.filter(Files::isRegularFile).toList();
        }
    }

    @Override
    public void close() {
        workers.shutdown();
        LOG.info("转码执行器已关闭");
    }
}
