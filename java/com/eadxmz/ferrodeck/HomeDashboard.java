package com.eadxmz.ferrodeck;

import android.app.ActivityManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.os.Handler;
import android.os.Looper;
import android.text.TextUtils;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Calendar;
import java.util.Collections;
import java.util.Date;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;

/**
 * Pure data & settings coordinator for the 11 Liquid Glass Home Dashboard widgets.
 * Fetches Prayer Times, Football, Cricket, Latest Releases, Top Media, News RSS,
 * Now in Cinemas, Weather, Notes, Calendar, and Memory Cleanup off the UI thread and
 * exposes structured JSON + detail lists to the GPU-accelerated Slint UI.
 */
public final class HomeDashboard {
    public static final String PREF = "home_dashboard_prefs";

    public static final String WIDGET_PRAYER = "prayer";
    public static final String WIDGET_FOOTBALL = "football";
    public static final String WIDGET_RELEASES = "releases";
    public static final String WIDGET_WEATHER = "weather";
    public static final String WIDGET_CRICKET = "cricket";
    public static final String WIDGET_NEWS = "news";
    public static final String WIDGET_TOP_MEDIA = "top_media";
    public static final String WIDGET_CINEMAS = "cinemas";
    public static final String WIDGET_NOTES = "notes";
    public static final String WIDGET_CALENDAR = "calendar";
    public static final String WIDGET_CLEANUP = "cleanup";

    public static final String[] DEFAULT_WIDGET_IDS = {
        WIDGET_PRAYER, WIDGET_FOOTBALL, WIDGET_RELEASES, WIDGET_WEATHER,
        WIDGET_CRICKET, WIDGET_NEWS, WIDGET_TOP_MEDIA, WIDGET_CINEMAS,
        WIDGET_NOTES, WIDGET_CALENDAR, WIDGET_CLEANUP
    };

    private static final String KEY_DASHBOARD_ENABLED = "dashboard_enabled";
    private static final String KEY_WIDGET_ORDER = "widget_order";
    private static final String KEY_PREFIX_WIDGET = "widget_enabled_";

    // Prayer prefs & methods
    private static final String KEY_PRAYER_LOC_AUTO = "prayer_loc_auto";
    private static final String KEY_PRAYER_LOC_NAME = "prayer_loc_name";
    private static final String KEY_PRAYER_LAT = "prayer_lat";
    private static final String KEY_PRAYER_LON = "prayer_lon";
    private static final String KEY_PRAYER_METHOD = "prayer_method";
    private static final String KEY_PRAYER_CACHE = "prayer_cache_json";
    private static final String KEY_PRAYER_CACHE_SIG = "prayer_cache_sig";
    private static final String KEY_PRAYER_CACHE_TS = "prayer_cache_ts";

    public static final int[] PRAYER_METHOD_IDS = { 2, 3, 4, 5, 13, 1, 8, 12, 15 };
    private static final String[] PRAYER_METHOD_NAMES = {
        "ISNA (North America)", "MWL (World)", "Umm Al-Qura (Makkah)", "Egyptian",
        "Diyanet (Turkey)", "Karachi (Hanafi)", "Gulf Region", "UOIF (France)", "Moonsighting"
    };

    public static final String[][] PRAYER_POPULAR_CITIES = {
        { "Mumbai, IN", "19.0760", "72.8777" },
        { "Delhi, IN", "28.6139", "77.2090" },
        { "Hyderabad, IN", "17.3850", "78.4867" },
        { "Istanbul, TR", "41.0082", "28.9784" },
        { "London, UK", "51.5072", "-0.1276" },
        { "Dubai, AE", "25.2048", "55.2708" },
        { "Riyadh, SA", "24.7136", "46.6753" },
        { "New York, US", "40.7128", "-74.0060" }
    };

    // Releases countries
    private static final String KEY_RELEASES_COUNTRIES = "releases_countries";

    // Football leagues & favorites
    private static final String KEY_FB_LEAGUE = "fb_league";
    private static final String KEY_FB_FAV_TEAM = "fb_fav_team";
    public static final String[][] FOOTBALL_LEAGUES = {
        { "all", "Top Leagues" },
        { "uefa.champions", "Champions League" },
        { "eng.1", "Premier League" },
        { "esp.1", "La Liga" },
        { "ger.1", "Bundesliga" },
        { "ita.1", "Serie A" },
        { "fra.1", "Ligue 1" },
        { "ind.1", "Indian Super League" }
    };

    // News countries
    private static final String KEY_NEWS_COUNTRY = "news_country";
    private static final String KEY_NEWS_CACHE_JSON = "news_cache_json";
    private static final String KEY_NEWS_CACHE_SIG = "news_cache_sig";
    public static final String[][] NEWS_COUNTRIES = {
        { "IN", "India", "en-IN", "IN:en" },
        { "US", "United States", "en-US", "US:en" },
        { "GB", "United Kingdom", "en-GB", "GB:en" },
        { "TR", "Turkey", "tr", "TR:tr" },
        { "AE", "UAE", "en-AE", "AE:en" },
        { "SA", "Saudi Arabia", "ar", "SA:ar" },
        { "DE", "Germany", "de", "DE:de" },
        { "FR", "France", "fr", "FR:fr" },
        { "AU", "Australia", "en-AU", "AU:en" },
        { "CA", "Canada", "en-CA", "CA:en" },
        { "JP", "Japan", "ja", "JP:ja" }
    };

    private static final ExecutorService EXEC = Ui.newIdlePool(3, 20L, "dash-io");
    private static final Handler MAIN = new Handler(Looper.getMainLooper());

    public static final class PrayerData {
        public String city = "";
        public String fajr = "05:15", sunrise = "06:35", dhuhr = "12:30", asr = "15:50", maghrib = "18:25", isha = "19:45";
    }

    public static final class MatchItem {
        public String leagueName = "", homeTeam = "", awayTeam = "", homeScore = "", awayScore = "", statusText = "";
        public String homeLogo = "", awayLogo = "";
        public boolean isLive, isFinished, isFav;
    }

    public static final class CricketMatch {
        public String series = "", team1 = "", team2 = "", score1 = "", score2 = "", status = "";
        public boolean isLive;
    }

    public static final class NewsHeadline {
        public String title = "", source = "LIVE";
    }

    private static volatile List<MatchItem> sMemFootball = new ArrayList<>();
    private static volatile long sFootballLastTs = 0L;
    private static volatile List<CricketMatch> sMemCricket = new ArrayList<>();
    private static volatile long sCricketLastTs = 0L;
    private static volatile List<Suggestions.Item> sMemReleases = new ArrayList<>();
    private static volatile long sReleasesLastTs = 0L;
    private static volatile List<Suggestions.Item> sMemTopMedia = new ArrayList<>();
    private static volatile long sTopMediaLastTs = 0L;
    private static volatile List<NewsHeadline> sMemNews = new ArrayList<>();
    private static volatile long sNewsLastTs = 0L;
    private static volatile String sNewsSig = "";
    private static volatile List<NowInCinemas.Film> sMemCinemas = new ArrayList<>();
    private static volatile long sCinemasLastTs = 0L;
    private static volatile List<NotesCalendarWidgets.CalEvent> sMemCal = new ArrayList<>();
    private static volatile long sCalLastTs = 0L;
    private static volatile int sCleanupFreedMb = -1;

    private HomeDashboard() { }

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences(PREF, Context.MODE_PRIVATE);
    }

    public static boolean isDashboardEnabled(Context c) {
        return prefs(c).getBoolean(KEY_DASHBOARD_ENABLED, true);
    }

    public static void setDashboardEnabled(Context c, boolean en) {
        prefs(c).edit().putBoolean(KEY_DASHBOARD_ENABLED, en).apply();
    }

    public static List<String> getWidgetOrder(Context c) {
        String raw = prefs(c).getString(KEY_WIDGET_ORDER, "");
        List<String> out = new ArrayList<>();
        if (raw != null && !raw.isEmpty()) {
            for (String part : raw.split(",")) {
                String p = part.trim();
                if (!p.isEmpty() && !out.contains(p)) {
                    for (String def : DEFAULT_WIDGET_IDS) {
                        if (def.equals(p)) {
                            out.add(p);
                            break;
                        }
                    }
                }
            }
        }
        for (String def : DEFAULT_WIDGET_IDS) {
            if (!out.contains(def)) out.add(def);
        }
        return out;
    }

    public static void setWidgetOrder(Context c, List<String> order) {
        if (order == null) return;
        prefs(c).edit().putString(KEY_WIDGET_ORDER, TextUtils.join(",", order)).apply();
    }

    public static void moveWidget(Context c, String id, int delta) {
        List<String> order = getWidgetOrder(c);
        int idx = order.indexOf(id);
        if (idx < 0) return;
        int target = Math.max(0, Math.min(order.size() - 1, idx + delta));
        if (target == idx) return;
        order.remove(idx);
        order.add(target, id);
        setWidgetOrder(c, order);
    }

    public static List<String> getEnabledWidgetOrder(Context c) {
        List<String> out = new ArrayList<>();
        for (String id : getWidgetOrder(c)) {
            if (isWidgetEnabledById(c, id)) out.add(id);
        }
        return out;
    }

    public static boolean isWidgetEnabledById(Context c, String id) {
        if (WIDGET_PRAYER.equals(id)) return prefs(c).getBoolean(KEY_PREFIX_WIDGET + id, false);
        return prefs(c).getBoolean(KEY_PREFIX_WIDGET + id, true);
    }

    public static void setWidgetEnabledById(Context c, String id, boolean en) {
        prefs(c).edit().putBoolean(KEY_PREFIX_WIDGET + id, en).apply();
    }

    public static String getWidgetTitleById(Context c, String id) {
        if (WIDGET_PRAYER.equals(id)) return I18n.resourceString(c, R.string.text_dash_prayer_times);
        if (WIDGET_FOOTBALL.equals(id)) return I18n.resourceString(c, R.string.text_dash_football);
        if (WIDGET_RELEASES.equals(id)) return I18n.resourceString(c, R.string.text_dash_latest_releases);
        if (WIDGET_WEATHER.equals(id)) return I18n.resourceString(c, R.string.text_weather);
        if (WIDGET_CRICKET.equals(id)) return I18n.resourceString(c, R.string.text_live_cricket_scores);
        if (WIDGET_NEWS.equals(id)) return I18n.resourceString(c, R.string.text_dash_news);
        if (WIDGET_TOP_MEDIA.equals(id)) return I18n.resourceString(c, R.string.text_dash_top_media);
        if (WIDGET_CINEMAS.equals(id)) return I18n.resourceString(c, R.string.text_dash_now_in_cinemas);
        if (WIDGET_NOTES.equals(id)) return NotesCalendarWidgets.getNotesTitle(c);
        if (WIDGET_CALENDAR.equals(id)) return I18n.resourceString(c, R.string.text_dash_calendar);
        if (WIDGET_CLEANUP.equals(id)) return I18n.resourceString(c, R.string.widget_cleanup_title);
        return id;
    }

    // -------------------------------------------------------------------------
    // Country / Lang helpers used by Search.java & NowInCinemas.java
    // -------------------------------------------------------------------------
    public static String defaultCountryForUiLang(Context c) {
        String lang = I18n.getLang(c);
        if (I18n.LANG_HI.equals(lang)) return "IN";
        if (I18n.LANG_TR.equals(lang)) return "TR";
        if (I18n.LANG_DE.equals(lang)) return "DE";
        if (I18n.LANG_FR.equals(lang)) return "FR";
        if (I18n.LANG_ES.equals(lang)) return "ES";
        if (I18n.LANG_IT.equals(lang)) return "IT";
        if (I18n.LANG_PT.equals(lang)) return "PT";
        if (I18n.LANG_PT_BR.equals(lang)) return "BR";
        if (I18n.LANG_JA.equals(lang)) return "JP";
        if (I18n.LANG_KO.equals(lang)) return "KR";
        if (I18n.LANG_AR.equals(lang)) return "SA";
        if (I18n.LANG_SV.equals(lang)) return "SE";
        if (I18n.LANG_PL.equals(lang)) return "PL";
        if (I18n.LANG_UK.equals(lang)) return "UA";
        String detected = Weather.countryCode(c);
        if (detected != null && detected.length() == 2) return detected.toUpperCase(Locale.US);
        String sys = Locale.getDefault().getCountry();
        if (sys != null && sys.length() == 2) return sys.toUpperCase(Locale.US);
        return "IN";
    }

    public static List<String> getEffectiveReleasesCountries(Context c) {
        String raw = prefs(c).getString(KEY_RELEASES_COUNTRIES, "");
        List<String> out = new ArrayList<>();
        if (raw != null && !raw.trim().isEmpty()) {
            for (String p : raw.split(",")) {
                String cc = p.trim().toUpperCase(Locale.US);
                if (cc.length() == 2 && !out.contains(cc)) out.add(cc);
            }
        }
        if (out.isEmpty()) out.add(defaultCountryForUiLang(c));
        return out;
    }

    public static void setReleasesCountry(Context c, String cc) {
        String v = (cc == null || cc.trim().isEmpty()) ? "" : cc.trim().toUpperCase(Locale.US);
        prefs(c).edit().putString(KEY_RELEASES_COUNTRIES, v).apply();
        sReleasesLastTs = 0L;
    }

    // -------------------------------------------------------------------------
    // Prayer Times
    // -------------------------------------------------------------------------
    public static boolean isPrayerLocationAuto(Context c) {
        return prefs(c).getBoolean(KEY_PRAYER_LOC_AUTO, true);
    }

    public static void setPrayerLocationAuto(Context c) {
        prefs(c).edit().putBoolean(KEY_PRAYER_LOC_AUTO, true).apply();
        invalidatePrayerCache(c);
    }

    public static void setPrayerLocation(Context c, String name, double lat, double lon) {
        prefs(c).edit()
                .putBoolean(KEY_PRAYER_LOC_AUTO, false)
                .putString(KEY_PRAYER_LOC_NAME, name)
                .putFloat(KEY_PRAYER_LAT, (float) lat)
                .putFloat(KEY_PRAYER_LON, (float) lon)
                .apply();
        invalidatePrayerCache(c);
    }

    public static int getPrayerMethod(Context c) {
        return prefs(c).getInt(KEY_PRAYER_METHOD, 2);
    }

    public static void setPrayerMethod(Context c, int methodId) {
        prefs(c).edit().putInt(KEY_PRAYER_METHOD, methodId).apply();
        invalidatePrayerCache(c);
    }

    public static String getPrayerMethodName(Context c) {
        int m = getPrayerMethod(c);
        for (int i = 0; i < PRAYER_METHOD_IDS.length; i++) {
            if (PRAYER_METHOD_IDS[i] == m) return PRAYER_METHOD_NAMES[i];
        }
        return "ISNA";
    }

    public static String getPrayerLocationSummary(Context c) {
        if (isPrayerLocationAuto(c)) {
            String wx = Weather.place(c);
            return "Auto" + (wx != null && !wx.isEmpty() ? " (" + wx + ")" : "");
        }
        return prefs(c).getString(KEY_PRAYER_LOC_NAME, "Custom");
    }

    public static void invalidatePrayerCache(Context c) {
        prefs(c).edit().remove(KEY_PRAYER_CACHE_TS).apply();
    }

    public interface PrayerCallback {
        void onResult(PrayerData data);
    }

    public static void fetchPrayerTimes(final Context rawCtx, final boolean force, final PrayerCallback cb) {
        if (rawCtx == null) return;
        final Context c = rawCtx.getApplicationContext();
        long age = System.currentTimeMillis() - prefs(c).getLong(KEY_PRAYER_CACHE_TS, 0L);
        if (!force && age < 6L * 3600_000L && !prefs(c).getString(KEY_PRAYER_CACHE, "").isEmpty()) {
            if (cb != null) MAIN.post(() -> cb.onResult(getCachedPrayer(c)));
            return;
        }
        EXEC.execute(() -> {
            try {
                Weather.Data w = Weather.cached(c);
                double lat = isPrayerLocationAuto(c)
                        ? (Weather.lat(c) != 0 ? Weather.lat(c) : 19.0760)
                        : prefs(c).getFloat(KEY_PRAYER_LAT, 19.0760f);
                double lon = isPrayerLocationAuto(c)
                        ? (Weather.lon(c) != 0 ? Weather.lon(c) : 72.8777)
                        : prefs(c).getFloat(KEY_PRAYER_LON, 72.8777f);
                String city = isPrayerLocationAuto(c)
                        ? (w != null && w.place != null ? w.place : "Mumbai")
                        : prefs(c).getString(KEY_PRAYER_LOC_NAME, "Custom");

                long epochSec = System.currentTimeMillis() / 1000L;
                int method = getPrayerMethod(c);
                String url = "https://api.aladhan.com/v1/timings/" + epochSec
                        + "?latitude=" + lat + "&longitude=" + lon + "&method=" + method;
                String raw = httpGet(url);
                JSONObject root = new JSONObject(raw);
                JSONObject data = root.getJSONObject("data");
                JSONObject tim = data.getJSONObject("timings");
                JSONObject cacheObj = new JSONObject();
                cacheObj.put("city", city);
                cacheObj.put("fajr", trimTime(tim.optString("Fajr", "05:15")));
                cacheObj.put("sunrise", trimTime(tim.optString("Sunrise", "06:35")));
                cacheObj.put("dhuhr", trimTime(tim.optString("Dhuhr", "12:30")));
                cacheObj.put("asr", trimTime(tim.optString("Asr", "15:50")));
                cacheObj.put("maghrib", trimTime(tim.optString("Maghrib", "18:25")));
                cacheObj.put("isha", trimTime(tim.optString("Isha", "19:45")));
                prefs(c).edit()
                        .putString(KEY_PRAYER_CACHE, cacheObj.toString())
                        .putLong(KEY_PRAYER_CACHE_TS, System.currentTimeMillis())
                        .apply();
            } catch (Throwable ignored) { }
            PrayerData out = getCachedPrayer(c);
            if (cb != null) MAIN.post(() -> cb.onResult(out));
            MainActivity.notifyDashboardUpdated();
        });
    }

    private static String trimTime(String s) {
        if (s == null) return "00:00";
        int sp = s.indexOf(' ');
        return sp > 0 ? s.substring(0, sp) : s;
    }

    public static PrayerData getCachedPrayer(Context c) {
        PrayerData pd = new PrayerData();
        String raw = prefs(c).getString(KEY_PRAYER_CACHE, "");
        if (!raw.isEmpty()) {
            try {
                JSONObject o = new JSONObject(raw);
                pd.city = o.optString("city", "");
                pd.fajr = o.optString("fajr", pd.fajr);
                pd.sunrise = o.optString("sunrise", pd.sunrise);
                pd.dhuhr = o.optString("dhuhr", pd.dhuhr);
                pd.asr = o.optString("asr", pd.asr);
                pd.maghrib = o.optString("maghrib", pd.maghrib);
                pd.isha = o.optString("isha", pd.isha);
            } catch (Throwable ignored) { }
        }
        return pd;
    }

    private static int[] computeNextPrayer(PrayerData d) {
        String[] times = { d.fajr, d.dhuhr, d.asr, d.maghrib, d.isha };
        Calendar now = Calendar.getInstance();
        int curMins = now.get(Calendar.HOUR_OF_DAY) * 60 + now.get(Calendar.MINUTE);
        for (int i = 0; i < times.length; i++) {
            int mins = parseHHMM(times[i]);
            if (mins > curMins) return new int[]{ i, mins - curMins };
        }
        int fMins = parseHHMM(times[0]);
        return new int[]{ 0, (1440 - curMins) + fMins };
    }

    private static int parseHHMM(String s) {
        try {
            String[] p = s.split(":");
            return Integer.parseInt(p[0].trim()) * 60 + Integer.parseInt(p[1].trim());
        } catch (Throwable t) {
            return 0;
        }
    }

    // -------------------------------------------------------------------------
    // Football (ESPN Scoreboard)
    // -------------------------------------------------------------------------
    public static String getFootballLeague(Context c) {
        return prefs(c).getString(KEY_FB_LEAGUE, "all");
    }

    public static void setFootballLeague(Context c, String code) {
        prefs(c).edit().putString(KEY_FB_LEAGUE, code == null ? "all" : code).apply();
        sFootballLastTs = 0L;
    }

    public static String getFavoriteClub(Context c) {
        return prefs(c).getString(KEY_FB_FAV_TEAM, "");
    }

    public static void setFavoriteClub(Context c, String club) {
        prefs(c).edit().putString(KEY_FB_FAV_TEAM, club == null ? "" : club.trim()).apply();
    }

    public static void fetchFootballMatches(final Context rawCtx, final boolean force, final Runnable onDone) {
        final Context c = rawCtx.getApplicationContext();
        long now = System.currentTimeMillis();
        if (!force && !sMemFootball.isEmpty() && (now - sFootballLastTs < 90_000L)) {
            if (onDone != null) MAIN.post(onDone);
            return;
        }
        EXEC.execute(() -> {
            List<MatchItem> out = new ArrayList<>();
            String sel = getFootballLeague(c);
            String fav = getFavoriteClub(c).toLowerCase(Locale.US);
            List<String> codes = new ArrayList<>();
            if ("all".equals(sel)) {
                codes.addAll(Arrays.asList("uefa.champions", "eng.1", "esp.1", "ger.1", "ita.1"));
            } else {
                codes.add(sel);
            }
            for (String code : codes) {
                try {
                    String raw = httpGet("https://site.api.espn.com/apis/site/v2/sports/soccer/" + code + "/scoreboard");
                    JSONObject root = new JSONObject(raw);
                    JSONArray leagues = root.optJSONArray("leagues");
                    String lgName = (leagues != null && leagues.length() > 0)
                            ? leagues.getJSONObject(0).optString("abbreviation", code) : code;
                    JSONArray events = root.optJSONArray("events");
                    if (events == null) continue;
                    for (int i = 0; i < events.length() && out.size() < 24; i++) {
                        JSONObject ev = events.optJSONObject(i);
                        if (ev == null) continue;
                        JSONArray comps = ev.optJSONArray("competitions");
                        if (comps == null || comps.length() == 0) continue;
                        JSONObject comp = comps.optJSONObject(0);
                        JSONArray competitors = comp.optJSONArray("competitors");
                        if (competitors == null || competitors.length() < 2) continue;
                        MatchItem m = new MatchItem();
                        m.leagueName = lgName;
                        JSONObject h = competitors.optJSONObject(0);
                        JSONObject a = competitors.optJSONObject(1);
                        if (h != null) {
                            JSONObject t = h.optJSONObject("team");
                            m.homeTeam = t != null ? t.optString("abbreviation", t.optString("shortDisplayName", "HOME")) : "HOME";
                            m.homeLogo = t != null ? t.optString("logo", "") : "";
                            m.homeScore = h.optString("score", "0");
                        }
                        if (a != null) {
                            JSONObject t = a.optJSONObject("team");
                            m.awayTeam = t != null ? t.optString("abbreviation", t.optString("shortDisplayName", "AWAY")) : "AWAY";
                            m.awayLogo = t != null ? t.optString("logo", "") : "";
                            m.awayScore = a.optString("score", "0");
                        }
                        JSONObject st = comp.optJSONObject("status");
                        if (st != null) {
                            JSONObject tp = st.optJSONObject("type");
                            if (tp != null) {
                                String state = tp.optString("state", "");
                                m.isLive = "in".equalsIgnoreCase(state);
                                m.isFinished = "post".equalsIgnoreCase(state);
                                m.statusText = tp.optString("shortDetail", tp.optString("description", ""));
                            }
                        }
                        if (!fav.isEmpty()) {
                            m.isFav = m.homeTeam.toLowerCase(Locale.US).contains(fav)
                                    || m.awayTeam.toLowerCase(Locale.US).contains(fav);
                        }
                        out.add(m);
                    }
                } catch (Throwable ignored) { }
            }
            Collections.sort(out, (x, y) -> {
                if (x.isFav != y.isFav) return x.isFav ? -1 : 1;
                if (x.isLive != y.isLive) return x.isLive ? -1 : 1;
                return 0;
            });
            if (!out.isEmpty()) {
                sMemFootball = out;
                sFootballLastTs = System.currentTimeMillis();
            }
            if (onDone != null) MAIN.post(onDone);
            MainActivity.notifyDashboardUpdated();
        });
    }

    // -------------------------------------------------------------------------
    // Cricket (ESPN Scoreboard)
    // -------------------------------------------------------------------------
    public static void fetchCricketMatches(final Context rawCtx, final boolean force, final Runnable onDone) {
        long now = System.currentTimeMillis();
        if (!force && !sMemCricket.isEmpty() && (now - sCricketLastTs < 120_000L)) {
            if (onDone != null) MAIN.post(onDone);
            return;
        }
        EXEC.execute(() -> {
            List<CricketMatch> out = new ArrayList<>();
            String[] urls = {
                "https://site.api.espn.com/apis/site/v2/sports/cricket/8676/scoreboard",
                "https://site.api.espn.com/apis/site/v2/sports/cricket/8048/scoreboard",
                "https://site.api.espn.com/apis/site/v2/sports/cricket/all/scoreboard"
            };
            for (String u : urls) {
                try {
                    String raw = httpGet(u);
                    JSONObject root = new JSONObject(raw);
                    JSONArray events = root.optJSONArray("events");
                    if (events == null) continue;
                    for (int i = 0; i < events.length(); i++) {
                        JSONObject ev = events.optJSONObject(i);
                        if (ev == null) continue;
                        JSONArray comps = ev.optJSONArray("competitions");
                        if (comps == null || comps.length() == 0) continue;
                        JSONObject comp = comps.optJSONObject(0);
                        JSONArray competitors = comp.optJSONArray("competitors");
                        if (competitors == null || competitors.length() < 2) continue;
                        CricketMatch cm = new CricketMatch();
                        JSONObject lg = ev.optJSONObject("league");
                        cm.series = lg != null ? lg.optString("abbreviation", lg.optString("name", "ICC")) : "ICC";
                        JSONObject c0 = competitors.optJSONObject(0);
                        JSONObject c1 = competitors.optJSONObject(1);
                        if (c0 != null) {
                            JSONObject t0 = c0.optJSONObject("team");
                            cm.team1 = t0 != null ? t0.optString("abbreviation", t0.optString("shortDisplayName", "T1")) : "T1";
                            cm.score1 = c0.optString("score", "");
                        }
                        if (c1 != null) {
                            JSONObject t1 = c1.optJSONObject("team");
                            cm.team2 = t1 != null ? t1.optString("abbreviation", t1.optString("shortDisplayName", "T2")) : "T2";
                            cm.score2 = c1.optString("score", "");
                        }
                        JSONObject st = comp.optJSONObject("status");
                        if (st != null && st.optJSONObject("type") != null) {
                            JSONObject tp = st.optJSONObject("type");
                            cm.isLive = "in".equalsIgnoreCase(tp.optString("state", ""));
                            cm.status = tp.optString("shortDetail", tp.optString("description", ""));
                        }
                        out.add(cm);
                    }
                    if (!out.isEmpty()) break;
                } catch (Throwable ignored) { }
            }
            if (!out.isEmpty()) {
                sMemCricket = out;
                sCricketLastTs = System.currentTimeMillis();
            }
            if (onDone != null) MAIN.post(onDone);
            MainActivity.notifyDashboardUpdated();
        });
    }

    // -------------------------------------------------------------------------
    // Releases, Top Media, News RSS, Cinemas, Calendar
    // -------------------------------------------------------------------------
    public static void fetchLatestReleases(final Context rawCtx, final boolean force, final Runnable onDone) {
        final Context c = rawCtx.getApplicationContext();
        if (!force && !sMemReleases.isEmpty() && (System.currentTimeMillis() - sReleasesLastTs < 1800_000L)) {
            if (onDone != null) MAIN.post(onDone);
            return;
        }
        EXEC.execute(() -> {
            try {
                List<String> cc = getEffectiveReleasesCountries(c);
                List<Suggestions.Item> list = Suggestions.fetchReleasesForCountries(c, cc);
                if (list != null && !list.isEmpty()) {
                    sMemReleases = list;
                    sReleasesLastTs = System.currentTimeMillis();
                }
            } catch (Throwable ignored) { }
            if (onDone != null) MAIN.post(onDone);
            MainActivity.notifyDashboardUpdated();
        });
    }

    public static void fetchTopMedia(final Context rawCtx, final boolean force, final Runnable onDone) {
        if (!force && !sMemTopMedia.isEmpty() && (System.currentTimeMillis() - sTopMediaLastTs < 3600_000L)) {
            if (onDone != null) MAIN.post(onDone);
            return;
        }
        EXEC.execute(() -> {
            List<Suggestions.Item> out = new ArrayList<>();
            String[] urls = {
                "https://v3-cinemeta.strem.io/catalog/series/top.json",
                "https://v3-cinemeta.strem.io/catalog/movie/top.json"
            };
            for (int uIdx = 0; uIdx < urls.length; uIdx++) {
                try {
                    String raw = httpGet(urls[uIdx]);
                    JSONArray metas = new JSONObject(raw).optJSONArray("metas");
                    if (metas == null) continue;
                    for (int i = 0; i < Math.min(12, metas.length()); i++) {
                        JSONObject m = metas.optJSONObject(i);
                        if (m == null) continue;
                        Suggestions.Item it = new Suggestions.Item();
                        it.key = m.optString("id", "");
                        it.title = m.optString("name", "");
                        it.type = uIdx == 0 ? "series" : "movie";
                        it.year = m.optString("releaseInfo", "");
                        it.backdrop = m.optString("poster", m.optString("background", ""));
                        try { it.rating = Float.parseFloat(m.optString("imdbRating", "0")); } catch (Throwable ignored) { }
                        if (!it.title.isEmpty()) out.add(it);
                    }
                } catch (Throwable ignored) { }
            }
            if (!out.isEmpty()) {
                sMemTopMedia = out;
                sTopMediaLastTs = System.currentTimeMillis();
            }
            if (onDone != null) MAIN.post(onDone);
            MainActivity.notifyDashboardUpdated();
        });
    }

    public static String getNewsCountry(Context c) {
        return prefs(c).getString(KEY_NEWS_COUNTRY, "auto");
    }

    public static void setNewsCountry(Context c, String cc) {
        String val = (cc == null || cc.trim().isEmpty()) ? "auto" : cc.trim().toUpperCase(Locale.US);
        prefs(c).edit().putString(KEY_NEWS_COUNTRY, val).remove(KEY_NEWS_CACHE_JSON).apply();
        sNewsLastTs = 0L;
    }

    public static String getEffectiveNewsCountry(Context c) {
        String saved = getNewsCountry(c);
        return "auto".equalsIgnoreCase(saved) ? defaultCountryForUiLang(c) : saved;
    }

    public static void fetchLiveNews(final Context rawCtx, final boolean force, final Runnable onDone) {
        final Context c = rawCtx.getApplicationContext();
        final String cc = getEffectiveNewsCountry(c);
        final String sig = I18n.getLang(c) + ":" + cc;
        if (!force && !sMemNews.isEmpty() && sig.equals(sNewsSig) && (System.currentTimeMillis() - sNewsLastTs < 15 * 60_000L)) {
            if (onDone != null) MAIN.post(onDone);
            return;
        }
        EXEC.execute(() -> {
            List<NewsHeadline> list = new ArrayList<>();
            try {
                String rssUrl = "https://news.google.com/rss?hl=en-US&gl=" + cc + "&ceid=" + cc + ":en";
                for (String[] row : NEWS_COUNTRIES) {
                    if (row[0].equalsIgnoreCase(cc)) {
                        rssUrl = "https://news.google.com/rss?hl=" + row[2] + "&gl=" + row[0] + "&ceid=" + row[3];
                        break;
                    }
                }
                String xml = httpGet(rssUrl);
                int pos = 0;
                while (list.size() < 15) {
                    int s = xml.indexOf("<item>", pos);
                    if (s < 0) break;
                    int e = xml.indexOf("</item>", s);
                    if (e < 0) break;
                    String blk = xml.substring(s, e);
                    pos = e + 7;
                    String title = extractXmlTag(blk, "title");
                    String src = extractXmlTag(blk, "source");
                    if (!title.isEmpty()) {
                        int d = title.lastIndexOf(" - ");
                        if (d > 10) {
                            if (src.isEmpty()) src = title.substring(d + 3).trim();
                            title = title.substring(0, d).trim();
                        }
                        NewsHeadline nh = new NewsHeadline();
                        nh.title = decodeXml(title);
                        nh.source = src.isEmpty() ? "LIVE" : decodeXml(src);
                        list.add(nh);
                    }
                }
            } catch (Throwable ignored) { }
            if (!list.isEmpty()) {
                sMemNews = list;
                sNewsSig = sig;
                sNewsLastTs = System.currentTimeMillis();
            }
            if (onDone != null) MAIN.post(onDone);
            MainActivity.notifyDashboardUpdated();
        });
    }

    public static void fetchNowInCinemas(final Context rawCtx, final boolean force) {
        final Context c = rawCtx.getApplicationContext();
        if (!force && NowInCinemas.isFresh(c)) {
            sMemCinemas = NowInCinemas.cached(c);
            NowInCinemas.syncTrailers(c, sMemCinemas, false);
            return;
        }
        EXEC.execute(() -> {
            NowInCinemas.Result r = NowInCinemas.fetch(c);
            if (!r.films.isEmpty()) {
                NowInCinemas.store(c, NowInCinemas.signature(c), r.films);
                NowInCinemas.syncTrailers(c, r.films, true);
                sMemCinemas = r.films;
            } else {
                sMemCinemas = NowInCinemas.cached(c);
            }
            sCinemasLastTs = System.currentTimeMillis();
            MainActivity.notifyDashboardUpdated();
        });
    }

    public static void fetchCalendar(final Context rawCtx, final boolean force) {
        final Context c = rawCtx.getApplicationContext();
        if (!force && !sMemCal.isEmpty() && (System.currentTimeMillis() - sCalLastTs < 120_000L)) return;
        EXEC.execute(() -> {
            sMemCal = NotesCalendarWidgets.loadUpcomingEventsSync(c, force);
            sCalLastTs = System.currentTimeMillis();
            MainActivity.notifyDashboardUpdated();
        });
    }

    public static void refreshAll(Context c, boolean force) {
        if (c == null || !isDashboardEnabled(c)) return;
        fetchPrayerTimes(c, force, null);
        fetchFootballMatches(c, force, null);
        fetchCricketMatches(c, force, null);
        fetchLatestReleases(c, force, null);
        fetchTopMedia(c, force, null);
        fetchLiveNews(c, force, null);
        fetchNowInCinemas(c, force);
        fetchCalendar(c, force);
    }

    public static void triggerMemoryCleanupWidget(Context c) {
        ControlCenterBridge.CleanResult cr = ControlCenterBridge.cleanMemory(c);
        sCleanupFreedMb = cr.freedMb;
        MainActivity.notifyDashboardUpdated();
    }

    public static String buildDashboardJson(Context c) {
        JSONArray arr = new JSONArray();
        if (c == null || !isDashboardEnabled(c)) return "[]";
        for (String id : getEnabledWidgetOrder(c)) {
            try {
                JSONObject card = buildWidgetObject(c, id);
                if (card != null) arr.put(card);
            } catch (Throwable ignored) { }
        }
        return arr.toString();
    }

    private static JSONObject buildWidgetObject(Context c, String id) throws Exception {
        JSONObject o = new JSONObject();
        o.put("id", id);
        o.put("header", getWidgetTitleById(c, id).toUpperCase(I18n.locale(c)));
        o.put("badge", "");
        o.put("title", "");
        o.put("line1", "");
        o.put("line2", "");
        o.put("poster_url", "");
        o.put("accent", "#38BDF8");

        switch (id) {
            case WIDGET_PRAYER: {
                PrayerData pd = getCachedPrayer(c);
                int[] next = computeNextPrayer(pd);
                String[] names = { "Fajr", "Dhuhr", "Asr", "Maghrib", "Isha" };
                String[] times = { pd.fajr, pd.dhuhr, pd.asr, pd.maghrib, pd.isha };
                int idx = next[0];
                int h = next[1] / 60, m = next[1] % 60;
                o.put("accent", "#34D399");
                o.put("badge", pd.city);
                o.put("title", names[idx] + "  " + times[idx]);
                o.put("line1", (h > 0 ? h + "h " : "") + m + "m remaining");
                o.put("line2", "F " + pd.fajr + " · D " + pd.dhuhr + " · M " + pd.maghrib + " · I " + pd.isha);
                break;
            }
            case WIDGET_FOOTBALL: {
                o.put("accent", "#38BDF8");
                if (sMemFootball.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.text_football_loading));
                } else {
                    int live = 0;
                    for (MatchItem m : sMemFootball) if (m.isLive) live++;
                    MatchItem m0 = sMemFootball.get(0);
                    o.put("badge", live > 0 ? (live + " LIVE") : m0.leagueName);
                    o.put("title", (m0.isFav ? "[Fav] " : "") + m0.homeTeam + " " + m0.homeScore + " - " + m0.awayScore + " " + m0.awayTeam);
                    o.put("line1", m0.statusText);
                    if (sMemFootball.size() > 1) {
                        MatchItem m1 = sMemFootball.get(1);
                        o.put("line2", m1.homeTeam + " " + m1.homeScore + "-" + m1.awayScore + " " + m1.awayTeam + " · " + m1.statusText);
                    }
                }
                break;
            }
            case WIDGET_RELEASES: {
                o.put("accent", "#A855F7");
                o.put("badge", TextUtils.join(",", getEffectiveReleasesCountries(c)));
                if (sMemReleases.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.text_releases_loading));
                } else {
                    Suggestions.Item it = sMemReleases.get(0);
                    o.put("title", it.title);
                    o.put("line1", ("tv".equalsIgnoreCase(it.type) ? "TV Series" : "Movie")
                            + (!it.year.isEmpty() ? " - " + it.year : "")
                            + (it.rating > 0 ? String.format(Locale.US, " - Rating %.1f", it.rating) : ""));
                    o.put("poster_url", it.backdrop != null ? it.backdrop : "");
                }
                break;
            }
            case WIDGET_WEATHER: {
                o.put("accent", "#FBBF24");
                Weather.Data w = Weather.cached(c);
                if (w == null) {
                    o.put("title", "—°");
                    o.put("line1", I18n.resourceString(c, R.string.text_weather_updating));
                } else {
                    o.put("badge", w.place != null ? w.place : "");
                    o.put("title", Weather.formatTemp(c, w.temp));
                    o.put("line1", Weather.describe(c, w.code, w.day));
                    if (w.days != null && w.days.size() > 1 && w.days.get(1) != null) {
                        o.put("line2", "Tmrw " + Weather.formatTemp(c, w.days.get(1).max) + " / " + Weather.formatTemp(c, w.days.get(1).min));
                    }
                }
                break;
            }
            case WIDGET_CRICKET: {
                o.put("accent", "#4ADE80");
                if (sMemCricket.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.text_loading_cricket_scores));
                } else {
                    CricketMatch m = sMemCricket.get(0);
                    o.put("badge", m.isLive ? "LIVE" : m.series);
                    o.put("title", m.team1 + " " + m.score1 + " vs " + m.team2 + " " + m.score2);
                    o.put("line1", m.status);
                }
                break;
            }
            case WIDGET_NEWS: {
                o.put("accent", "#F87171");
                o.put("badge", getEffectiveNewsCountry(c));
                if (sMemNews.isEmpty()) {
                    o.put("title", "Loading news...");
                } else {
                    NewsHeadline nh = sMemNews.get(0);
                    o.put("title", nh.title);
                    o.put("line1", nh.source);
                    if (sMemNews.size() > 1) o.put("line2", sMemNews.get(1).title);
                }
                break;
            }
            case WIDGET_TOP_MEDIA: {
                o.put("accent", "#F59E0B");
                if (sMemTopMedia.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.text_loading_imdb_top));
                } else {
                    Suggestions.Item it = sMemTopMedia.get(0);
                    o.put("title", it.title);
                    o.put("line1", it.year + (it.rating > 0 ? String.format(Locale.US, " - Rating %.1f", it.rating) : ""));
                    o.put("poster_url", it.backdrop != null ? it.backdrop : "");
                }
                break;
            }
            case WIDGET_CINEMAS: {
                o.put("accent", "#EC4899");
                o.put("badge", NowInCinemas.country(c));
                List<NowInCinemas.Film> films = !sMemCinemas.isEmpty() ? sMemCinemas : NowInCinemas.cached(c);
                if (films == null || films.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.cinema_loading));
                } else {
                    NowInCinemas.Film f = films.get(0);
                    String dDate = NowInCinemas.displayDate(c, f);
                    String rate = f.rating > 0 ? String.format(Locale.US, "Rating %.1f", f.rating) : "";
                    String sub = (!dDate.isEmpty() && !rate.isEmpty()) ? (dDate + " · " + rate)
                            : (!dDate.isEmpty() ? dDate : rate);
                    o.put("title", f.title);
                    o.put("line1", sub);
                    o.put("poster_url", f.poster != null ? f.poster : "");
                }
                break;
            }
            case WIDGET_NOTES: {
                o.put("accent", "#FACC15");
                List<NotesCalendarWidgets.NoteItem> items = NotesCalendarWidgets.getNoteItems(c);
                int remaining = 0;
                for (NotesCalendarWidgets.NoteItem it : items) if (!it.done) remaining++;
                o.put("badge", remaining > 0 ? (remaining + " left") : "");
                if (!items.isEmpty()) {
                    o.put("title", (items.get(0).done ? "[Done] " : "- ") + items.get(0).text);
                    if (items.size() > 1) o.put("line1", (items.get(1).done ? "[Done] " : "- ") + items.get(1).text);
                } else {
                    String memo = NotesCalendarWidgets.getNotesFreeText(c).trim();
                    o.put("title", memo.isEmpty() ? I18n.resourceString(c, R.string.notes_empty_card) : memo);
                }
                break;
            }
            case WIDGET_CALENDAR: {
                o.put("accent", "#60A5FA");
                o.put("badge", sMemCal.isEmpty() ? "" : (sMemCal.size() + " upcoming"));
                if (sMemCal.isEmpty()) {
                    o.put("title", I18n.resourceString(c, R.string.cal_empty_card));
                } else {
                    NotesCalendarWidgets.CalEvent e0 = sMemCal.get(0);
                    o.put("title", e0.title);
                    o.put("line1", NotesCalendarWidgets.formatEventShortWhen(c, e0));
                    if (sMemCal.size() > 1) {
                        NotesCalendarWidgets.CalEvent e1 = sMemCal.get(1);
                        o.put("line2", e1.title + " · " + NotesCalendarWidgets.formatEventShortWhen(c, e1));
                    }
                }
                break;
            }
            case WIDGET_CLEANUP: {
                o.put("accent", "#22D3EE");
                ActivityManager am = c.getSystemService(ActivityManager.class);
                ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
                if (am != null) am.getMemoryInfo(mi);
                long freeMb = mi.availMem / (1024L * 1024L);
                long totalMb = Math.max(1L, mi.totalMem / (1024L * 1024L));
                long usedMb = Math.max(0L, totalMb - freeMb);
                o.put("badge", freeMb + " MB free");
                o.put("title", sCleanupFreedMb >= 0
                        ? ("Freed " + sCleanupFreedMb + " MB")
                        : (usedMb + " / " + totalMb + " MB"));
                o.put("line1", I18n.resourceString(c, R.string.widget_cleanup_tap_clean));
                break;
            }
        }
        return o;
    }

    public static String getWidgetDetailJson(Context c, String id) {
        try {
            JSONObject out = new JSONObject();
            out.put("id", id);
            out.put("title", getWidgetTitleById(c, id));
            JSONArray rows = new JSONArray();
            switch (id) {
                case WIDGET_PRAYER: {
                    PrayerData pd = getCachedPrayer(c);
                    String[] names = { "Fajr", "Sunrise", "Dhuhr", "Asr", "Maghrib", "Isha" };
                    String[] vals = { pd.fajr, pd.sunrise, pd.dhuhr, pd.asr, pd.maghrib, pd.isha };
                    for (int i = 0; i < names.length; i++) {
                        rows.put(new JSONObject().put("title", names[i]).put("sub", vals[i]).put("tag", pd.city));
                    }
                    break;
                }
                case WIDGET_FOOTBALL: {
                    for (MatchItem m : sMemFootball) {
                        rows.put(new JSONObject()
                                .put("title", (m.isFav ? "[Fav] " : "") + m.homeTeam + " " + m.homeScore + " - " + m.awayScore + " " + m.awayTeam)
                                .put("sub", m.leagueName + " · " + m.statusText)
                                .put("tag", m.isLive ? "LIVE" : ""));
                    }
                    break;
                }
                case WIDGET_CRICKET: {
                    for (CricketMatch m : sMemCricket) {
                        rows.put(new JSONObject()
                                .put("title", m.team1 + " " + m.score1 + " vs " + m.team2 + " " + m.score2)
                                .put("sub", m.series + " · " + m.status)
                                .put("tag", m.isLive ? "LIVE" : ""));
                    }
                    break;
                }
                case WIDGET_RELEASES: {
                    for (Suggestions.Item it : sMemReleases) {
                        rows.put(new JSONObject().put("title", it.title)
                                .put("sub", it.year + (it.rating > 0 ? String.format(Locale.US, " - Rating %.1f", it.rating) : ""))
                                .put("action", "search:" + it.title));
                    }
                    break;
                }
                case WIDGET_TOP_MEDIA: {
                    for (Suggestions.Item it : sMemTopMedia) {
                        rows.put(new JSONObject().put("title", it.title)
                                .put("sub", ("series".equalsIgnoreCase(it.type) ? "Series" : "Movie") + " · " + it.year)
                                .put("action", "search:" + it.title));
                    }
                    break;
                }
                case WIDGET_CINEMAS: {
                    List<NowInCinemas.Film> films = !sMemCinemas.isEmpty() ? sMemCinemas : NowInCinemas.cached(c);
                    for (NowInCinemas.Film f : films) {
                        java.io.File local = NowInCinemas.localTrailer(c, f);
                        String act;
                        if (local != null) {
                            act = "trailer:" + android.net.Uri.fromFile(local).toString();
                        } else if (f.youtube != null && !f.youtube.isEmpty()) {
                            act = "yt:" + f.youtube;
                        } else {
                            act = "cinema_trailer:" + f.id;
                        }
                        String dDate = NowInCinemas.displayDate(c, f);
                        String rate = f.rating > 0 ? String.format(Locale.US, "Rating %.1f", f.rating) : "";
                        String sub = (!dDate.isEmpty() && !rate.isEmpty()) ? (dDate + " · " + rate)
                                : (!dDate.isEmpty() ? dDate : rate);
                        rows.put(new JSONObject().put("title", f.title).put("sub", sub).put("action", act));
                    }
                    break;
                }
                case WIDGET_NEWS: {
                    for (NewsHeadline nh : sMemNews) {
                        rows.put(new JSONObject().put("title", nh.title).put("sub", nh.source));
                    }
                    break;
                }
                case WIDGET_NOTES: {
                    List<NotesCalendarWidgets.NoteItem> items = NotesCalendarWidgets.getNoteItems(c);
                    for (int i = 0; i < items.size(); i++) {
                        NotesCalendarWidgets.NoteItem it = items.get(i);
                        rows.put(new JSONObject().put("title", (it.done ? "[x] " : "[ ] ") + it.text)
                                .put("sub", it.done ? "Completed" : "Tap to mark done")
                                .put("action", "note_toggle:" + i));
                    }
                    break;
                }
                case WIDGET_CALENDAR: {
                    for (NotesCalendarWidgets.CalEvent ev : sMemCal) {
                        rows.put(new JSONObject().put("title", ev.title)
                                .put("sub", NotesCalendarWidgets.formatEventShortWhen(c, ev) + (ev.location.isEmpty() ? "" : (" · " + ev.location)))
                                .put("tag", ev.source));
                    }
                    break;
                }
            }
            out.put("rows", rows);
            return out.toString();
        } catch (Throwable t) {
            return "{}";
        }
    }

    private static String httpGet(String urlStr) throws Exception {
        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) new URL(urlStr).openConnection();
            conn.setConnectTimeout(6000);
            conn.setReadTimeout(7000);
            conn.setRequestProperty("User-Agent", "FerroDeck/2.3 (Android TV)");
            StringBuilder sb = new StringBuilder();
            try (BufferedReader br = new BufferedReader(new InputStreamReader(conn.getInputStream(), StandardCharsets.UTF_8))) {
                String line;
                while ((line = br.readLine()) != null) sb.append(line).append('\n');
            }
            return sb.toString();
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    private static String extractXmlTag(String xml, String tag) {
        int s = xml.indexOf("<" + tag);
        if (s < 0) return "";
        int gt = xml.indexOf('>', s);
        if (gt < 0) return "";
        int e = xml.indexOf("</" + tag + ">", gt);
        if (e < 0) return "";
        String inner = xml.substring(gt + 1, e).trim();
        if (inner.startsWith("<![CDATA[") && inner.endsWith("]]>")) {
            inner = inner.substring(9, inner.length() - 3).trim();
        }
        return inner;
    }

    private static String decodeXml(String s) {
        return s.replace("&amp;", "&").replace("&quot;", "\"")
                .replace("&#39;", "'").replace("&apos;", "'")
                .replace("&lt;", "<").replace("&gt;", ">");
    }
}
