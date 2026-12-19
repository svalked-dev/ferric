package dev.ferric.bridge;

import java.io.*;
import java.util.*;

/**
 * Минимальный Java-мост для серверной стороны Ferric.
 * Протокол: JSON-строки по stdin/stdout (одна строка = одно сообщение).
 *
 * Сообщения от Rust:
 *   {"type":"hello","version":1}
 *   {"type":"event","name":"ServerStart","tick":0}
 *   {"type":"shutdown"}
 *
 * Ответы в Rust:
 *   {"type":"ready","java":"<version>"}
 *   {"type":"ok","name":"..."}
 *   {"type":"log","msg":"..."}
 *   {"type":"bye"}
 */
public class Bridge {
    public static void main(String[] args) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, "UTF-8"));
        PrintWriter out = new PrintWriter(new OutputStreamWriter(System.out, "UTF-8"), true);
        out.println("{\"type\":\"ready\",\"java\":\"" + esc(System.getProperty("java.version")) + "\"}");
        String line;
        while ((line = in.readLine()) != null) {
            line = line.trim();
            if (line.isEmpty()) continue;
            String type = field(line, "type");
            if ("shutdown".equals(type)) {
                out.println("{\"type\":\"bye\"}");
                break;
            } else if ("event".equals(type)) {
                String name = field(line, "name");
                // Здесь можно вызывать Java-моды/плагины. Пока — подтверждение.
                out.println("{\"type\":\"ok\",\"name\":\"" + esc(name) + "\"}");
            } else if ("hello".equals(type)) {
                out.println("{\"type\":\"ok\",\"name\":\"hello\"}");
            } else {
                out.println("{\"type\":\"error\",\"msg\":\"unknown type: " + esc(type) + "\"}");
            }
        }
    }

    // Минимальный парсер поля из плоского JSON-объекта (без вложенности).
    static String field(String json, String key) {
        String needle = "\"" + key + "\"";
        int i = json.indexOf(needle);
        if (i < 0) return "";
        i = json.indexOf(':', i + needle.length());
        if (i < 0) return "";
        i++;
        while (i < json.length() && Character.isWhitespace(json.charAt(i))) i++;
        if (i >= json.length()) return "";
        if (json.charAt(i) == '"') {
            int j = i + 1;
            StringBuilder sb = new StringBuilder();
            while (j < json.length()) {
                char c = json.charAt(j);
                if (c == '\\' && j + 1 < json.length()) { sb.append(json.charAt(j + 1)); j += 2; continue; }
                if (c == '"') break;
                sb.append(c); j++;
            }
            return sb.toString();
        } else {
            int j = i;
            while (j < json.length() && ",} \t\r\n".indexOf(json.charAt(j)) < 0) j++;
            return json.substring(i, j);
        }
    }

    static String esc(String s) {
        if (s == null) return "";
        return s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n").replace("\r", "\\r");
    }
}
