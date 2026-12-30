package com.eadxmz.ferrodeck;

import android.content.Context;
import android.content.Intent;
import android.media.tv.TvContract;
import android.media.tv.TvInputInfo;
import android.media.tv.TvInputManager;
import org.json.JSONArray;
import org.json.JSONObject;
import java.util.List;

/** Thin TvInputManager JNI shim: enumerates physical HDMI/AV/tuner ports and switches passthrough. */
final class InputsShim {
    private InputsShim() { }

    static String queryInputsJson(Context c) {
        JSONArray arr = new JSONArray();
        try {
            TvInputManager tm = (TvInputManager) c.getSystemService(Context.TV_INPUT_SERVICE);
            List<TvInputInfo> infos = tm != null ? tm.getTvInputList() : null;
            if (infos != null) {
                for (TvInputInfo info : infos) {
                    if (info == null || info.getParentId() != null) continue;
                    if (!info.isPassthroughInput() && info.getType() != TvInputInfo.TYPE_TUNER) continue;
                    String id = info.getId();
                    CharSequence custom = info.loadCustomLabel(c);
                    CharSequence lbl = (custom != null && custom.length() > 0) ? custom : info.loadLabel(c);
                    boolean connected = tm.getInputState(id) != TvInputManager.INPUT_STATE_DISCONNECTED;
                    String kind = info.getType() == TvInputInfo.TYPE_HDMI ? "hdmi"
                            : (info.getType() == TvInputInfo.TYPE_TUNER ? "antenna" : "av");
                    arr.put(new JSONObject()
                            .put("key", id)
                            .put("id", id)
                            .put("label", lbl != null ? lbl.toString() : "HDMI")
                            .put("type", kind)
                            .put("connected", connected)
                            .put("signal_spec", connected ? "ACTIVE · HDMI" : "DISCONNECTED"));
                }
            }
        } catch (Throwable ignored) { }
        return arr.toString();
    }

    static void openInput(Context c, String inputId) {
        try {
            Intent i = new Intent(Intent.ACTION_VIEW, TvContract.buildChannelUriForPassthroughInput(inputId))
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            c.startActivity(i);
        } catch (Throwable ignored) { }
    }
}
