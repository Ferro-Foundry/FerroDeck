package com.eadxmz.ferrodeck;

import android.Manifest;
import android.content.ContentUris;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.provider.CalendarContract;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Calendar;
import java.util.Collections;
import java.util.Comparator;
import java.util.Date;
import java.util.List;
import java.util.Locale;
import java.util.TimeZone;

/**
 * Pure data layer for Shared Notes (checklist + memo) and Calendar (Android CalendarContract +
 * iCal .ics URL + local household events) backing the Slint Home Dashboard widgets and modals.
 */
final class NotesCalendarWidgets {
    static final int REQ_CALENDAR_PERM = 7305;

    private static final String PREF = "home_dashboard_prefs";
    private static final String KEY_NOTES_TITLE = "notes_title";
    private static final String KEY_NOTES_ITEMS = "notes_items_json";
    private static final String KEY_NOTES_TEXT = "notes_free_text";

    private static final String KEY_CAL_LOCAL_EVENTS = "cal_local_events_json";
    private static final String KEY_CAL_ICAL_URL = "cal_ical_url";
    private static final String KEY_CAL_ICAL_CACHE = "cal_ical_cache_raw";
    private static final String KEY_CAL_ICAL_CACHE_TS = "cal_ical_cache_ts";

    private NotesCalendarWidgets() { }

    private static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences(PREF, Context.MODE_PRIVATE);
    }

    static final class NoteItem {
        String text;
        boolean done;

        NoteItem(String text, boolean done) {
            this.text = text != null ? text : "";
            this.done = done;
        }
    }

    static String getNotesTitle(Context c) {
        String s = prefs(c).getString(KEY_NOTES_TITLE, "").trim();
        return s.isEmpty() ? I18n.resourceString(c, R.string.text_dash_notes) : s;
    }

    static void setNotesTitle(Context c, String title) {
        prefs(c).edit().putString(KEY_NOTES_TITLE, title == null ? "" : title.trim()).apply();
    }

    static String getNotesFreeText(Context c) {
        return prefs(c).getString(KEY_NOTES_TEXT, "");
    }

    static void setNotesFreeText(Context c, String text) {
        prefs(c).edit().putString(KEY_NOTES_TEXT, text == null ? "" : text).apply();
    }

    static List<NoteItem> getNoteItems(Context c) {
        List<NoteItem> out = new ArrayList<>();
        String raw = prefs(c).getString(KEY_NOTES_ITEMS, "");
        if (raw == null || raw.isEmpty()) return out;
        try {
            JSONArray arr = new JSONArray(raw);
            for (int i = 0; i < arr.length(); i++) {
                JSONObject o = arr.optJSONObject(i);
                if (o == null) continue;
                String t = o.optString("t", "").trim();
                if (!t.isEmpty()) out.add(new NoteItem(t, o.optBoolean("d", false)));
            }
        } catch (Throwable ignored) { }
        return out;
    }

    static void saveNoteItems(Context c, List<NoteItem> items) {
        JSONArray arr = new JSONArray();
        if (items != null) {
            for (NoteItem it : items) {
                if (it == null || it.text == null || it.text.trim().isEmpty()) continue;
                try {
                    JSONObject o = new JSONObject();
                    o.put("t", it.text.trim());
                    o.put("d", it.done);
                    arr.put(o);
                } catch (Throwable ignored) { }
            }
        }
        prefs(c).edit().putString(KEY_NOTES_ITEMS, arr.toString()).apply();
    }

    static void addNoteItem(Context c, String text) {
        if (text == null || text.trim().isEmpty()) return;
        List<NoteItem> list = getNoteItems(c);
        list.add(new NoteItem(text.trim(), false));
        saveNoteItems(c, list);
    }

    static void toggleNoteItem(Context c, int idx) {
        List<NoteItem> list = getNoteItems(c);
        if (idx >= 0 && idx < list.size()) {
            list.get(idx).done = !list.get(idx).done;
            saveNoteItems(c, list);
        }
    }

    static void deleteNoteItem(Context c, int idx) {
        List<NoteItem> list = getNoteItems(c);
        if (idx >= 0 && idx < list.size()) {
            list.remove(idx);
            saveNoteItems(c, list);
        }
    }

    static void clearDoneNotes(Context c) {
        List<NoteItem> list = getNoteItems(c);
        List<NoteItem> kept = new ArrayList<>();
        for (NoteItem it : list) {
            if (!it.done) kept.add(it);
        }
        saveNoteItems(c, kept);
    }

    static final class CalEvent {
        String id = "";
        String title = "";
        String location = "";
        String source = "local";
        long startMs;
        boolean allDay;
    }

    static boolean hasCalendarPermission(Context c) {
        return c != null && c.checkSelfPermission(Manifest.permission.READ_CALENDAR)
                == PackageManager.PERMISSION_GRANTED;
    }

    static String getIcalUrl(Context c) {
        return prefs(c).getString(KEY_CAL_ICAL_URL, "").trim();
    }

    static void setIcalUrl(Context c, String url) {
        String clean = url == null ? "" : url.trim();
        if (clean.startsWith("webcal://")) {
            clean = "https://" + clean.substring("webcal://".length());
        }
        prefs(c).edit()
                .putString(KEY_CAL_ICAL_URL, clean)
                .remove(KEY_CAL_ICAL_CACHE_TS)
                .apply();
    }

    static List<CalEvent> getLocalEvents(Context c) {
        List<CalEvent> out = new ArrayList<>();
        String raw = prefs(c).getString(KEY_CAL_LOCAL_EVENTS, "");
        if (raw == null || raw.isEmpty()) return out;
        try {
            JSONArray arr = new JSONArray(raw);
            for (int i = 0; i < arr.length(); i++) {
                JSONObject o = arr.optJSONObject(i);
                if (o == null) continue;
                CalEvent ev = new CalEvent();
                ev.id = o.optString("id", String.valueOf(i));
                ev.title = o.optString("title", "").trim();
                ev.startMs = o.optLong("startMs", 0L);
                ev.allDay = o.optBoolean("allDay", false);
                ev.source = "local";
                if (!ev.title.isEmpty() && ev.startMs > 0) out.add(ev);
            }
        } catch (Throwable ignored) { }
        return out;
    }

    static void addLocalEvent(Context c, String title, long startMs, boolean allDay) {
        if (title == null || title.trim().isEmpty()) return;
        List<CalEvent> list = getLocalEvents(c);
        CalEvent ev = new CalEvent();
        ev.id = "loc_" + System.currentTimeMillis();
        ev.title = title.trim();
        ev.startMs = startMs;
        ev.allDay = allDay;
        ev.source = "local";
        list.add(ev);
        saveLocalEvents(c, list);
    }

    static void deleteLocalEvent(Context c, String id) {
        List<CalEvent> list = getLocalEvents(c);
        for (int i = list.size() - 1; i >= 0; i--) {
            if (id.equals(list.get(i).id)) list.remove(i);
        }
        saveLocalEvents(c, list);
    }

    private static void saveLocalEvents(Context c, List<CalEvent> list) {
        JSONArray arr = new JSONArray();
        for (CalEvent ev : list) {
            try {
                JSONObject o = new JSONObject();
                o.put("id", ev.id);
                o.put("title", ev.title);
                o.put("startMs", ev.startMs);
                o.put("allDay", ev.allDay);
                arr.put(o);
            } catch (Throwable ignored) { }
        }
        prefs(c).edit().putString(KEY_CAL_LOCAL_EVENTS, arr.toString()).apply();
    }

    static long startOfTodayMs() {
        Calendar cal = Calendar.getInstance();
        cal.set(Calendar.HOUR_OF_DAY, 0);
        cal.set(Calendar.MINUTE, 0);
        cal.set(Calendar.SECOND, 0);
        cal.set(Calendar.MILLISECOND, 0);
        return cal.getTimeInMillis();
    }

    static List<CalEvent> loadUpcomingEventsSync(Context c, boolean forceRefreshIcal) {
        long startWin = startOfTodayMs();
        long endWin = startWin + 14L * 86_400_000L;
        List<CalEvent> merged = new ArrayList<>();

        for (CalEvent ev : getLocalEvents(c)) {
            if (ev.startMs >= startWin && ev.startMs <= endWin) {
                merged.add(ev);
            }
        }

        if (hasCalendarPermission(c)) {
            Cursor cur = null;
            try {
                Uri.Builder builder = CalendarContract.Instances.CONTENT_URI.buildUpon();
                ContentUris.appendId(builder, startWin);
                ContentUris.appendId(builder, endWin);
                String[] proj = {
                    CalendarContract.Instances.EVENT_ID,
                    CalendarContract.Instances.TITLE,
                    CalendarContract.Instances.BEGIN,
                    CalendarContract.Instances.ALL_DAY,
                    CalendarContract.Instances.EVENT_LOCATION
                };
                cur = c.getContentResolver().query(
                        builder.build(), proj, null, null, CalendarContract.Instances.BEGIN + " ASC");
                if (cur != null) {
                    int count = 0;
                    while (cur.moveToNext() && count < 40) {
                        String title = cur.isNull(1) ? "" : cur.getString(1);
                        if (title == null || title.trim().isEmpty()) continue;
                        long begin = cur.getLong(2);
                        boolean allDay = cur.getInt(3) != 0;
                        if (allDay) begin = utcMidnightToLocalMidnight(begin);
                        if (begin < startWin || begin > endWin) continue;
                        CalEvent ev = new CalEvent();
                        ev.id = "dev_" + cur.getLong(0) + "_" + begin;
                        ev.title = title.trim();
                        ev.startMs = begin;
                        ev.allDay = allDay;
                        ev.location = cur.isNull(4) ? "" : (cur.getString(4) != null ? cur.getString(4).trim() : "");
                        ev.source = "device";
                        merged.add(ev);
                        count++;
                    }
                }
            } catch (Throwable ignored) {
            } finally {
                if (cur != null) try { cur.close(); } catch (Throwable ignored) { }
            }
        }

        String icalUrl = getIcalUrl(c);
        if (!icalUrl.isEmpty()) {
            String icsBody = fetchOrCachedIcal(c, icalUrl, forceRefreshIcal);
            if (icsBody != null && !icsBody.isEmpty()) {
                merged.addAll(parseIcalEvents(icsBody, startWin, endWin));
            }
        }

        Collections.sort(merged, Comparator.comparingLong(a -> a.startMs));
        return merged;
    }

    private static long utcMidnightToLocalMidnight(long utcMs) {
        Calendar utc = Calendar.getInstance(TimeZone.getTimeZone("UTC"));
        utc.setTimeInMillis(utcMs);
        Calendar loc = Calendar.getInstance();
        loc.set(utc.get(Calendar.YEAR), utc.get(Calendar.MONTH), utc.get(Calendar.DAY_OF_MONTH), 0, 0, 0);
        loc.set(Calendar.MILLISECOND, 0);
        return loc.getTimeInMillis();
    }

    private static String fetchOrCachedIcal(Context c, String urlStr, boolean force) {
        SharedPreferences sp = prefs(c);
        long age = System.currentTimeMillis() - sp.getLong(KEY_CAL_ICAL_CACHE_TS, 0L);
        String cached = sp.getString(KEY_CAL_ICAL_CACHE, "");
        if (!force && !cached.isEmpty() && age < 30L * 60_000L) return cached;
        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) new URL(urlStr).openConnection();
            conn.setConnectTimeout(6000);
            conn.setReadTimeout(7000);
            conn.setRequestProperty("User-Agent", "FerroDeck/2.3");
            if (conn.getResponseCode() == 200) {
                StringBuilder sb = new StringBuilder();
                try (BufferedReader br = new BufferedReader(
                        new InputStreamReader(conn.getInputStream(), StandardCharsets.UTF_8), 8192)) {
                    String line;
                    while ((line = br.readLine()) != null && sb.length() < 512_000) {
                        sb.append(line).append('\n');
                    }
                }
                String res = sb.toString();
                sp.edit().putString(KEY_CAL_ICAL_CACHE, res)
                        .putLong(KEY_CAL_ICAL_CACHE_TS, System.currentTimeMillis()).apply();
                return res;
            }
        } catch (Throwable ignored) {
        } finally {
            if (conn != null) conn.disconnect();
        }
        return cached;
    }

    private static List<CalEvent> parseIcalEvents(String ics, long startWin, long endWin) {
        List<CalEvent> out = new ArrayList<>();
        String unfolded = ics.replaceAll("\\r?\\n[ \\t]", "");
        String[] lines = unfolded.split("\\r?\\n");
        boolean inEvent = false;
        String summary = "", dtStart = "", location = "";
        for (String raw : lines) {
            String line = raw.trim();
            if ("BEGIN:VEVENT".equalsIgnoreCase(line)) {
                inEvent = true;
                summary = "";
                dtStart = "";
                location = "";
            } else if ("END:VEVENT".equalsIgnoreCase(line)) {
                if (inEvent && !summary.isEmpty() && !dtStart.isEmpty()) {
                    long[] parsed = parseIcalDate(dtStart);
                    if (parsed != null && parsed[0] >= startWin && parsed[0] <= endWin) {
                        CalEvent ev = new CalEvent();
                        ev.id = "ics_" + parsed[0] + "_" + summary.hashCode();
                        ev.title = unescapeIcal(summary);
                        ev.location = unescapeIcal(location);
                        ev.startMs = parsed[0];
                        ev.allDay = parsed[1] == 1L;
                        ev.source = "ical";
                        out.add(ev);
                    }
                }
                inEvent = false;
            } else if (inEvent) {
                int colon = line.indexOf(':');
                if (colon <= 0) continue;
                String key = line.substring(0, colon).toUpperCase(Locale.ROOT);
                String val = line.substring(colon + 1).trim();
                if (key.equals("SUMMARY") || key.startsWith("SUMMARY;")) summary = val;
                else if (key.equals("DTSTART") || key.startsWith("DTSTART;")) dtStart = val;
                else if (key.equals("LOCATION") || key.startsWith("LOCATION;")) location = val;
            }
        }
        return out;
    }

    private static String unescapeIcal(String s) {
        if (s == null) return "";
        return s.replace("\\n", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim();
    }

    private static long[] parseIcalDate(String val) {
        if (val == null || val.length() < 8) return null;
        try {
            if (val.length() == 8 && !val.contains("T")) {
                SimpleDateFormat df = new SimpleDateFormat("yyyyMMdd", Locale.US);
                Date d = df.parse(val);
                return d != null ? new long[]{d.getTime(), 1L} : null;
            }
            boolean utc = val.endsWith("Z");
            String clean = utc ? val.substring(0, val.length() - 1) : val;
            if (clean.length() >= 15) {
                SimpleDateFormat df = new SimpleDateFormat("yyyyMMdd'T'HHmmss", Locale.US);
                if (utc) df.setTimeZone(TimeZone.getTimeZone("UTC"));
                Date d = df.parse(clean.substring(0, 15));
                return d != null ? new long[]{d.getTime(), 0L} : null;
            }
        } catch (Throwable ignored) { }
        return null;
    }

    static String formatEventShortWhen(Context c, CalEvent ev) {
        long today = startOfTodayMs();
        long tomorrow = today + 86_400_000L;
        long dayAfter = tomorrow + 86_400_000L;
        Locale loc = I18n.locale(c);
        SimpleDateFormat tf = new SimpleDateFormat(Scenes.isClock24h(c) ? "HH:mm" : "h:mm a", loc);
        SimpleDateFormat df = new SimpleDateFormat("EEE d", loc);

        if (ev.startMs >= today && ev.startMs < tomorrow) {
            return ev.allDay ? I18n.resourceString(c, R.string.cal_today) : tf.format(new Date(ev.startMs));
        }
        if (ev.startMs >= tomorrow && ev.startMs < dayAfter) {
            return I18n.resourceString(c, R.string.cal_tomorrow_short) + (ev.allDay ? "" : " " + tf.format(new Date(ev.startMs)));
        }
        return df.format(new Date(ev.startMs)) + (ev.allDay ? "" : " " + tf.format(new Date(ev.startMs)));
    }
}
