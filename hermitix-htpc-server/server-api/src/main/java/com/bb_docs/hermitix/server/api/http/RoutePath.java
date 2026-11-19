package com.bb_docs.hermitix.server.api.http;

import java.util.HashMap;
import java.util.Map;
import java.util.Optional;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** 路径模板匹配：/api/media/{id} → 正则；命中返回路径变量。 */
public final class RoutePath {

    private RoutePath() {
    }

    public static Optional<Map<String, String>> match(String template, String path) {
        if (template.equals(path)) {
            return Optional.of(Map.of());
        }
        Pattern p = toPattern(template);
        Matcher m = p.matcher(path);
        if (!m.matches()) {
            return Optional.empty();
        }
        Map<String, String> vars = new HashMap<>();
        String[] names = paramNames(template);
        for (int i = 0; i < names.length && i < m.groupCount(); i++) {
            vars.put(names[i], m.group(i + 1));
        }
        return Optional.of(vars);
    }

    private static Pattern toPattern(String template) {
        StringBuilder sb = new StringBuilder("^");
        for (String seg : template.split("/", -1)) {
            if (seg.isEmpty()) {
                continue;
            }
            sb.append('/');
            if (seg.startsWith("{") && seg.endsWith("}")) {
                sb.append("([^/]+)");
            } else {
                sb.append(Pattern.quote(seg));
            }
        }
        sb.append("$");
        return Pattern.compile(sb.toString());
    }

    private static String[] paramNames(String template) {
        return java.util.Arrays.stream(template.split("/", -1))
                .filter(s -> s.startsWith("{") && s.endsWith("}"))
                .map(s -> s.substring(1, s.length() - 1))
                .toArray(String[]::new);
    }
}
