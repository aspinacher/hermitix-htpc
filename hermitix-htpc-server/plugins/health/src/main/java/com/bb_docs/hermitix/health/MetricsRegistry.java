package com.bb_docs.hermitix.health;

import java.math.BigDecimal;
import java.math.RoundingMode;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 自研轻量指标登记（03 CP-8 FP-C82：计数器 + 计时器，禁第三方依赖）。
 * render() 输出 Prometheus 文本格式（Content-Type: text/plain; version=0.0.4）。
 * 线程安全：键值原子更新，渲染输出按字典序确定。
 */
public final class MetricsRegistry {

    private static final String COUNTER_SUFFIX = "_total";
    private static final long NANOS_PER_SECOND = 1000000000L;

    private final Map<String, CounterSeries> counters = new ConcurrentHashMap<>();
    private final Map<String, TimerSeries> timers = new ConcurrentHashMap<>();

    private record CounterSeries(String base, String labels, long value) {
    }

    private record TimerSeries(String base, String labels, long count, long sumNanos, long maxNanos) {
    }

    // ---------- 计数器 ----------

    public void increment(String name) {
        increment(name, Map.of(), 1);
    }

    public void increment(String name, long delta) {
        increment(name, Map.of(), delta);
    }

    public void increment(String name, Map<String, String> labels, long delta) {
        if (delta < 0) {
            throw new IllegalArgumentException("counter delta 不能为负: " + delta);
        }
        String key = seriesKey(name, labels);
        counters.merge(key, new CounterSeries(baseName(name), renderLabels(labels), delta),
                (a, b) -> new CounterSeries(a.base(), a.labels(), a.value() + b.value()));
    }

    public long counterValue(String name) {
        return counterValue(name, Map.of());
    }

    public long counterValue(String name, Map<String, String> labels) {
        CounterSeries s = counters.get(seriesKey(name, labels));
        return s == null ? 0 : s.value();
    }

    // ---------- 计时器 ----------

    public void record(String name, long nanos) {
        record(name, Map.of(), nanos);
    }

    public void record(String name, Map<String, String> labels, long nanos) {
        if (nanos < 0) {
            throw new IllegalArgumentException("duration 不能为负: " + nanos);
        }
        String key = seriesKey(name, labels);
        timers.compute(key, (k, v) -> v == null
                ? new TimerSeries(baseName(name), renderLabels(labels), 1, nanos, nanos)
                : new TimerSeries(v.base(), v.labels(), v.count() + 1, v.sumNanos() + nanos,
                        Math.max(v.maxNanos(), nanos)));
    }

    public long timerCount(String name) {
        return timerCount(name, Map.of());
    }

    public long timerCount(String name, Map<String, String> labels) {
        TimerSeries s = timers.get(seriesKey(name, labels));
        return s == null ? 0 : s.count();
    }

    public BigDecimal timerSumSeconds(String name) {
        return timerSumSeconds(name, Map.of());
    }

    public BigDecimal timerSumSeconds(String name, Map<String, String> labels) {
        TimerSeries s = timers.get(seriesKey(name, labels));
        return s == null ? BigDecimal.ZERO : seconds(s.sumNanos());
    }

    public BigDecimal timerMaxSeconds(String name) {
        return timerMaxSeconds(name, Map.of());
    }

    public BigDecimal timerMaxSeconds(String name, Map<String, String> labels) {
        TimerSeries s = timers.get(seriesKey(name, labels));
        return s == null ? BigDecimal.ZERO : seconds(s.maxNanos());
    }

    // ---------- Prometheus 文本渲染 ----------

    /** 空登记时返回空串（无样本可暴露）。 */
    public String render() {
        StringBuilder sb = new StringBuilder();
        Set<String> counterTypes = new HashSet<>();
        List<String> counterKeys = new ArrayList<>(counters.keySet());
        Collections.sort(counterKeys);
        for (String key : counterKeys) {
            CounterSeries c = counters.get(key);
            String typeName = c.base() + COUNTER_SUFFIX;
            if (counterTypes.add(typeName)) {
            sb.append("# TYPE ").append(typeName).append(" counter").append((char) 10);
            }
            sb.append(typeName).append(c.labels()).append(' ').append(c.value()).append((char) 10);
        }
        Set<String> timerTypes = new HashSet<>();
        List<String> timerKeys = new ArrayList<>(timers.keySet());
        Collections.sort(timerKeys);
        for (String key : timerKeys) {
            TimerSeries t = timers.get(key);
            if (timerTypes.add(t.base())) {
                sb.append("# TYPE ").append(t.base()).append(" summary").append((char) 10);
            }
            sb.append(t.base()).append("_count").append(t.labels()).append(' ').append(t.count()).append((char) 10);
            sb.append(t.base()).append("_sum").append(t.labels()).append(' ').append(seconds(t.sumNanos()).toPlainString()).append((char) 10);
            sb.append(t.base()).append("_max").append(t.labels()).append(' ').append(seconds(t.maxNanos()).toPlainString()).append((char) 10);
        }
        return sb.toString();
    }

    // ---------- 内部 ----------

    private static String seriesKey(String name, Map<String, String> labels) {
        return baseName(name) + renderLabels(labels);
    }

    private static String baseName(String name) {
        return sanitize(name);
    }

    /** 标签渲染：键排序 + 值转义（Prometheus 文本规范）。 */
    private static String renderLabels(Map<String, String> labels) {
        if (labels == null || labels.isEmpty()) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        sb.append('{');
        boolean first = true;
        for (Map.Entry<String, String> e : new TreeMap<>(labels).entrySet()) {
            if (!first) {
                sb.append(',');
            }
            first = false;
            sb.append(sanitize(e.getKey())).append('=').append('"').append(escape(e.getValue())).append('"');
        }
        sb.append('}');
        return sb.toString();
    }

    /** 转义反斜杠/双引号/换行（字符码书写，避免源码反斜杠转义）。 */
    private static String escape(String value) {
        StringBuilder sb = new StringBuilder(value.length() + 8);
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            if (c == (char) 92 || c == (char) 34 || c == (char) 10) {
                sb.append((char) 92);
            }
            sb.append(c);
        }
        return sb.toString();
    }

    /** 指标名/标签键合法化：[a-zA-Z_:][a-zA-Z0-9_:]*，非法字符替换为下划线。 */
    private static String sanitize(String raw) {
        String s = raw == null ? "" : raw.trim();
        StringBuilder sb = new StringBuilder(s.length());
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '_' || c == ':';
            sb.append(ok ? c : '_');
        }
        String out = sb.toString();
        if (out.isEmpty()) {
            return "metric";
        }
        char first = out.charAt(0);
        boolean firstOk = (first >= 'a' && first <= 'z') || (first >= 'A' && first <= 'Z')
                || first == '_' || first == ':';
        return firstOk ? out : "_" + out;
    }

    private static BigDecimal seconds(long nanos) {
        return BigDecimal.valueOf(nanos)
                .divide(BigDecimal.valueOf(NANOS_PER_SECOND), 9, RoundingMode.HALF_UP)
                .stripTrailingZeros();
    }

    /** 仅供测试/调试：当前样本字符串化（含空态）。 */
    @Override
    public String toString() {
        return "MetricsRegistry" + render();
    }
}
