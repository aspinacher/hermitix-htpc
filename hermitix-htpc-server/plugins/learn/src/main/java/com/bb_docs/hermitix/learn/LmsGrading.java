package com.bb_docs.hermitix.learn;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;

/** G6 LMS · B3 客观题自动评分引擎（LRN-08：客观题自动评分一致率 100%，金样题库回归；分册1 §6 B3 口径）。
 * <p>范围=客观题四值 single_choice/multi_choice/true_false/fill_blank；主观题 short_answer/essay 留人工
 * （LmsAttemptEndpoints.gradeAttempt 教师批改分支）。比对为纯函数（response/answer → boolean），
 * 同输入必同输出——幂等重评一致率 100% 的引擎基础。</p>
 *
 * <p>归一化语义（实现决定，批次回报披露）：response_json/answer_json 为 TEXT 透传存储，接受
 * JSON 或裸文本两种形态——
 * <ul>
 *   <li>JSON 对象：取 choice/answer/value/response 首个存在字段（标量转文本）；均无则回退原文；</li>
 *   <li>JSON 数组：逐元素转文本（multi_choice 集合比对用）；</li>
 *   <li>JSON 解析失败：按去空白原文处理。</li>
 * </ul>
 * single_choice=trim+大写比对；true_false=同义集归一（true/t/yes/y/1 ↔ false/f/no/n/0）；
 * multi_choice=元素 trim+大写、去重、排序后集合比对（顺序无关）；fill_blank=scalarText 归一（与
 * single_choice/true_false 同口径，兼容 JSON 包装与裸文本）后 trim+忽略大小写。</p> */
final class LmsGrading {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Set<String> TRUE_WORDS = Set.of("true", "t", "yes", "y", "1");
    private static final Set<String> FALSE_WORDS = Set.of("false", "f", "no", "n", "0");
    private static final List<String> VALUE_FIELDS = List.of("choice", "answer", "value", "response");

    private LmsGrading() {
    }

    /** 客观题判定（分册1 §2.1 E10 kind 六值中的前四值）。 */
    static boolean isObjective(String kind) {
        return LmsSupport.QUESTION_OBJECTIVE_KIND.contains(kind);
    }

    /** 客观题答案比对：一致=true（得满分），不一致或任一侧缺失=false（得 0 分）。 */
    static boolean objectiveMatches(String kind, String responseJson, String answerJson) {
        String expected = answerJson;
        String actual = responseJson;
        if (expected == null || expected.isBlank() || actual == null || actual.isBlank()) {
            return false;
        }
        return switch (kind) {
            case "single_choice" -> matchSingle(actual, expected);
            case "multi_choice" -> matchMulti(actual, expected);
            case "true_false" -> matchTrueFalse(actual, expected);
            case "fill_blank" -> scalarText(actual).trim().equalsIgnoreCase(scalarText(expected).trim());
            default -> false;
        };
    }

    private static boolean matchSingle(String actual, String expected) {
        String a = scalarText(actual);
        String b = scalarText(expected);
        return a != null && b != null && a.trim().toUpperCase(Locale.ROOT).equals(b.trim().toUpperCase(Locale.ROOT));
    }

    private static boolean matchTrueFalse(String actual, String expected) {
        String a = normalizeBool(scalarText(actual));
        String b = normalizeBool(scalarText(expected));
        return a != null && b != null && a.equals(b);
    }

    private static boolean matchMulti(String actual, String expected) {
        Set<String> a = choiceSet(actual);
        Set<String> b = choiceSet(expected);
        return !a.isEmpty() && a.equals(b);
    }

    private static String normalizeBool(String value) {
        if (value == null) {
            return null;
        }
        String lowered = value.trim().toLowerCase(Locale.ROOT);
        if (TRUE_WORDS.contains(lowered)) {
            return "true";
        }
        if (FALSE_WORDS.contains(lowered)) {
            return "false";
        }
        return lowered;
    }

    /** 单值提取：JSON 对象取首个存在值字段；数组/对象无值字段回退原文；标量/裸文本直接转文本。 */
    private static String scalarText(String raw) {
        JsonNode node = parseLenient(raw);
        if (node == null) {
            return raw.trim();
        }
        if (node.isObject()) {
            for (String field : VALUE_FIELDS) {
                JsonNode value = node.get(field);
                if (value != null && !value.isNull()) {
                    return scalarOf(value);
                }
            }
            return raw.trim();
        }
        if (node.isValueNode()) {
            return scalarOf(node);
        }
        return raw.trim();
    }

    /** 多选集合提取：数组逐元素；字符串按分隔符（逗号/分号/空白，含中文标点）切分；元素 trim+大写。 */
    private static Set<String> choiceSet(String raw) {
        Set<String> out = new TreeSet<>();
        JsonNode node = parseLenient(raw);
        List<String> parts = new ArrayList<>();
        if (node != null && node.isArray()) {
            for (JsonNode element : node) {
                if (!element.isNull()) {
                    parts.add(scalarOf(element));
                }
            }
        } else {
            String text = node != null && node.isValueNode() ? scalarOf(node) : raw;
            for (String part : text.split("[,，;；\\s]+")) {
                parts.add(part);
            }
        }
        for (String part : parts) {
            String trimmed = part.trim();
            if (!trimmed.isEmpty()) {
                out.add(trimmed.toUpperCase(Locale.ROOT));
            }
        }
        return out;
    }

    private static String scalarOf(JsonNode node) {
        if (node.isTextual()) {
            return node.asText();
        }
        if (node.isBoolean()) {
            return String.valueOf(node.asBoolean());
        }
        if (node.isNumber()) {
            return node.asText();
        }
        return node.toString();
    }

    /** 宽松 JSON 解析：失败/空白 → null（按裸文本处理）。 */
    private static JsonNode parseLenient(String raw) {
        if (raw == null || raw.isBlank()) {
            return null;
        }
        try {
            JsonNode node = JSON.readTree(raw);
            return node == null || node.isNull() ? null : node;
        } catch (Exception malformed) {
            return null;
        }
    }
}
