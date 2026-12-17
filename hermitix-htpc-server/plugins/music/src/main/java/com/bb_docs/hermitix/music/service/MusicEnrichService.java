package com.bb_docs.hermitix.music.service;

import com.bb_docs.hermitix.music.mapper.MusicMetadataMapper;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.List;

/**
 * MUS-02 刮削完整率——duration 补全服务（T-MUS-08「服务端补解析为增强项」的数据面承载）。
 *
 * <p>口径：
 * <ul>
 *   <li>只处理请求者可见（SEC-02 user_id 过滤）且 duration_seconds IS NULL 的曲目；
 *       已有值不覆盖（updateDuration 带 IS NULL 守卫，DB 层不变量）；</li>
 *   <li>批量上限由调用方传入（端点层 clamp 1..100，缺省 20）——扫描链不内联探测（保持扫描轻快，
 *       补全为显式运维动作；media 懒探测+缓存同思路，本批不建缓存表）；</li>
 *   <li>对象读取走 {@link ByteReader} 缝（生产=MusicStorage.read 全量字节；测试=内存替身）；
 *       单曲读取失败/解析不出仅计数上报，绝不阻断批量（sidecar 歌词捡取同纪律）；</li>
 *   <li>解析器 {@link MusicAudioDuration}（第279轮·BE-02：ffprobe 路线——临时文件探测 + Jackson 解析；
 *       ogg/opus 等 ffprobe 能力内格式亦可出时长）；解析不出 unsupported 不猜值，ffprobe 不可用诚实降级。</li>
 * </ul>
 */
public final class MusicEnrichService {

    private static final Logger LOG = LoggerFactory.getLogger(MusicEnrichService.class);

    /** 对象字节读取缝：生产由 MusicStorage.read 提供；测试用内存替身驱动（不连 S3）。 */
    public interface ByteReader {
        byte[] read(String key);
    }

    /** 单曲失败明细（上报截断至 MAX_FAILURES_REPORTED 条，防大库回包膨胀）。 */
    public record ItemFailure(String trackId, String reason) {
    }

    /**
     * 补全结果：scanned=本批取回的待补全曲目数；updated=成功写入时长数；
     * unsupported=格式不支持/头部缺失（不猜值）；failed=读取失败/并发已有时长；
     * failures=明细（截断）。
     */
    public record Result(int scanned, int updated, int unsupported, int failed,
                         List<ItemFailure> failures) {
    }

    private static final int MAX_FAILURES_REPORTED = 20;

    private final DataAccess data;
    private final ByteReader reader;

    public MusicEnrichService(DataAccess data, ByteReader reader) {
        this.data = data;
        this.reader = reader;
    }

    public Result enrich(String userId, int limit) {
        MusicMetadataMapper meta = data.mapper(MusicMetadataMapper.class);
        List<Track> missing = meta.findMissingDurationVisible(userId, limit);
        int updated = 0;
        int unsupported = 0;
        int failed = 0;
        List<ItemFailure> failures = new ArrayList<>();
        for (Track track : missing) {
            byte[] bytes;
            try {
                bytes = reader.read(track.getObjectKey());
            } catch (RuntimeException readFailure) {
                failed++;
                addFailure(failures, track.getId(), "对象读取失败: "
                        + String.valueOf(readFailure.getMessage()));
                continue;
            }
            Integer seconds;
            try {
                seconds = MusicAudioDuration.parseSeconds(track.getFormat(), bytes);
            } catch (RuntimeException parseFailure) {
                seconds = null; // 解析器防御：任何异常按缺失处理（不阻断批量）
                LOG.warn("duration 解析异常 track={} key={} detail={}", track.getId(),
                        track.getObjectKey(), String.valueOf(parseFailure.getMessage()));
            }
            if (seconds == null || seconds <= 0) {
                unsupported++;
                addFailure(failures, track.getId(),
                        "格式不支持或时长缺失（format=" + track.getFormat() + "）");
                continue;
            }
            if (meta.updateDuration(track.getId(), seconds) > 0) {
                updated++;
            } else {
                failed++; // IS NULL 守卫未命中=并发已有时长（不覆盖）
                addFailure(failures, track.getId(), "并发已有时长，未覆盖");
            }
        }
        Result result = new Result(missing.size(), updated, unsupported, failed, failures);
        LOG.info("duration 补全完成 user={} 取回={} 写入={} 不支持={} 失败={}",
                userId, result.scanned(), result.updated(), result.unsupported(), result.failed());
        return result;
    }

    private static void addFailure(List<ItemFailure> failures, String trackId, String reason) {
        if (failures.size() < MAX_FAILURES_REPORTED) {
            failures.add(new ItemFailure(trackId, reason));
        }
    }
}
