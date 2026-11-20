package com.bb_docs.hermitix.music.service;

import com.bb_docs.hermitix.music.mapper.AlbumMapper;
import com.bb_docs.hermitix.music.mapper.ArtistMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.Album;
import com.bb_docs.hermitix.music.model.Artist;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;

/**
 * 音乐库扫描（MU-1）：把对象存储前缀下的音频文件解析为 艺术家/专辑/曲目 三级模型。
 * <p>路径约定：&lt;prefix&gt;/&lt;artist&gt;/&lt;album&gt;/&lt;nn-title&gt;.&lt;ext&gt;；层级不足回落「未知艺术家/未知专辑」。
 * <p>幂等：按 object_key 分块 IN 判重（media 容量压测惯例），新曲目单语句多值 INSERT；
 * 已存在曲目仅补齐缺失字段（title/album 归属）。艺术家/专辑按名 upsert（先查后插，扫描单线程）。
 */
public final class MusicScanService {

    private static final Logger LOG = LoggerFactory.getLogger(MusicScanService.class);

    public static final int DEFAULT_LIMIT = 2000;
    private static final int CHUNK = 500;
    private static final List<String> AUDIO_EXT = List.of(
            "mp3", "flac", "m4a", "ogg", "oga", "wav", "aac", "opus", "wma", "ape");

    /** 对象列举缝：生产由 MusicStorage.listKeys 提供；测试用内存替身驱动（不连 S3）。 */
    public interface KeyLister {
        List<S3Object> list(String prefix, int limit);
    }

    /** 扫描结果 */
    public record Result(String prefix, int objects, int added, int refreshed, int skipped) {
    }

    private final MusicConfig cfg;
    private final DataAccess data;
    private final KeyLister lister;

    public MusicScanService(MusicConfig cfg, DataAccess data, MusicStorage storage) {
        this(cfg, data, storage::listKeys);
    }

    public MusicScanService(MusicConfig cfg, DataAccess data, KeyLister lister) {
        this.cfg = cfg;
        this.data = data;
        this.lister = lister;
    }

    public Result scan(String prefix, String userId) {
        String effectivePrefix = (prefix == null || prefix.isBlank()) ? cfg.musicPrefix() : prefix;
        int max = cfg.scanMaxObjects() > 0 ? cfg.scanMaxObjects() : DEFAULT_LIMIT;

        List<S3Object> objects = lister.list(effectivePrefix, max);
        List<S3Object> audios = new ArrayList<>();
        for (S3Object o : objects) {
            if (isAudio(o.key())) {
                audios.add(o);
            }
        }

        // 1. 分块 IN 判重
        Map<String, Track> existing = new HashMap<>();
        TrackMapper tracks = data.mapper(TrackMapper.class);
        for (int from = 0; from < audios.size(); from += CHUNK) {
            List<String> keys = new ArrayList<>();
            for (S3Object o : audios.subList(from, Math.min(from + CHUNK, audios.size()))) {
                keys.add(o.key());
            }
            for (Track row : tracks.findByKeys(keys)) {
                existing.put(row.getObjectKey(), row);
            }
        }

        // 2. 分拣 + 艺术家/专辑 upsert
        ArtistMapper artists = data.mapper(ArtistMapper.class);
        AlbumMapper albums = data.mapper(AlbumMapper.class);
        List<Track> inserts = new ArrayList<>();
        List<Track> refreshes = new ArrayList<>();
        Map<String, Artist> artistCache = new HashMap<>();
        Map<String, Album> albumCache = new HashMap<>();
        for (S3Object o : audios) {
            String key = o.key();
            Track existingRow = existing.get(key);
            Parsed p = parse(key, effectivePrefix);
            if (existingRow == null) {
                Artist artist = upsertArtist(artists, artistCache, p.artist());
                Album album = upsertAlbum(albums, albumCache, artist, p.album());
                Track t = new Track();
                t.setId(UUID.randomUUID().toString());
                t.setAlbumId(album.getId());
                t.setUserId(userId == null || userId.isBlank() ? "local" : userId);
                t.setObjectKey(key);
                t.setFileSize(o.size());
                t.setTitle(p.title());
                t.setTrackNo(p.trackNo());
                t.setFormat(p.format());
                t.setCreatedAt(LocalDateTime.now());
                inserts.add(t);
            } else {
                boolean titleMissing = existingRow.getTitle() == null || existingRow.getTitle().isBlank();
                boolean albumMissing = existingRow.getAlbumId() == null || existingRow.getAlbumId().isBlank();
                if (titleMissing || albumMissing) {
                    Artist artist = upsertArtist(artists, artistCache, p.artist());
                    Album album = upsertAlbum(albums, albumCache, artist, p.album());
                    Track patch = new Track();
                    patch.setObjectKey(key);
                    patch.setTitle(titleMissing ? p.title() : null);
                    patch.setAlbumId(albumMissing ? album.getId() : null);
                    refreshes.add(patch);
                }
            }
        }

        // 3. 批量写 / 逐条刷新
        if (!inserts.isEmpty()) {
            tracks.insertBatch(inserts);
        }
        for (Track patch : refreshes) {
            tracks.refresh(patch);
        }

        int skipped = objects.size() - audios.size();
        Result r = new Result(effectivePrefix, objects.size(), inserts.size(), refreshes.size(), skipped);
        LOG.info("音乐库扫描完成 prefix={} 对象={} 音频={} 新增={} 刷新={} 跳过={}",
                effectivePrefix, objects.size(), audios.size(), inserts.size(), refreshes.size(), skipped);
        return r;
    }

    private boolean isAudio(String key) {
        int dot = key.lastIndexOf('.');
        if (dot < 0 || dot == key.length() - 1) {
            return false;
        }
        String ext = key.substring(dot + 1).toLowerCase(Locale.ROOT);
        return AUDIO_EXT.contains(ext);
    }

    record Parsed(String artist, String album, String title, Integer trackNo, String format) {
    }

    /** 解析对象键：剥前缀 → [artist]/[album]/文件名（nn-title.ext）；层级不足回落未知。 */
    Parsed parse(String key, String prefix) {
        String rel = key;
        if (prefix != null && !prefix.isBlank() && rel.startsWith(prefix)) {
            rel = rel.substring(prefix.length());
        }
        String[] parts = rel.split("/");
        String file = parts[parts.length - 1];
        String artist = parts.length >= 3 ? parts[parts.length - 3] : "未知艺术家";
        String album = parts.length >= 2 ? parts[parts.length - 2] : "未知专辑";
        int dot = file.lastIndexOf('.');
        String stem = dot > 0 ? file.substring(0, dot) : file;
        String format = dot > 0 ? file.substring(dot + 1).toLowerCase(Locale.ROOT) : "";
        Integer trackNo = null;
        String title = stem;
        java.util.regex.Matcher m = java.util.regex.Pattern
                .compile("^(\\d{1,3})\\s*[-_.]?\\s*(.+)$").matcher(stem);
        if (m.matches()) {
            trackNo = Integer.parseInt(m.group(1));
            title = m.group(2);
        }
        return new Parsed(artist, album, title, trackNo, format);
    }

    private Artist upsertArtist(ArtistMapper mapper, Map<String, Artist> cache, String name) {
        Artist cached = cache.get(name);
        if (cached != null) {
            return cached;
        }
        Artist artist = mapper.findByName(name);
        if (artist == null) {
            artist = new Artist();
            artist.setId(UUID.randomUUID().toString());
            artist.setName(name);
            artist.setCreatedAt(LocalDateTime.now());
            mapper.insert(artist);
        }
        cache.put(name, artist);
        return artist;
    }

    private Album upsertAlbum(AlbumMapper mapper, Map<String, Album> cache, Artist artist, String name) {
        String cacheKey = artist.getId() + "::" + name;
        Album cached = cache.get(cacheKey);
        if (cached != null) {
            return cached;
        }
        Album album = mapper.findByName(artist.getId(), name);
        if (album == null) {
            album = new Album();
            album.setId(UUID.randomUUID().toString());
            album.setArtistId(artist.getId());
            album.setName(name);
            album.setCreatedAt(LocalDateTime.now());
            mapper.insert(album);
        }
        cache.put(cacheKey, album);
        return album;
    }
}
