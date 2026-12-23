package app.howl.audio;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * The call's Xiaomi HyperOS 3 Super Island payload. The phone builds the
 * ordinary ongoing call notification and puts this JSON and the matching
 * pictures and actions in its extras. HyperOS draws the island only when the
 * app has the Super Island service; every other device keeps the ordinary
 * notification.
 *
 * The expanded island, lock screen and notification card use template 12
 * (IM text + button component 1): chatInfo + actions. The big and small
 * summary use template 6 (image-text 1 + equal-width digits):
 * imageTextInfoLeft + sameWidthDigitInfo. Both templates are in the official
 * library and work on OS2 and OS3.
 */
final class CallIsland {
    static final String PARAM = "miui.focus.param";
    static final String ACTIONS = "miui.focus.actions";
    static final String PICS = "miui.focus.pics";

    static final String ACTION_MIC = "miui.focus.action_mic";
    static final String ACTION_LEAVE = "miui.focus.action_leave";
    static final String PIC_MIC = "miui.focus.pic_mic";

    // Seconds. The island's default is one hour, but a call may run longer;
    // Xiaomi's admission rules allow a service to last up to twelve hours.
    private static final int ISLAND_TIMEOUT_SECONDS = 12 * 60 * 60;

    private CallIsland() {}

    /**
     * Builds the JSON for "miui.focus.param".
     *
     * @param heading the channel's name, or the call title before the room names it
     * @param server the server's name, possibly empty
     * @param since when the call began, in milliseconds since the Unix epoch
     * @param now the current time, in milliseconds since the Unix epoch
     * @param hasMic whether the call offers a microphone action
     * @param hasLeave whether the call offers a leave action
     */
    static String param(
            String heading, String server, long since, long now,
            boolean hasMic, boolean hasLeave) {
        try {
            JSONObject pic = new JSONObject()
                    .put("type", 1)
                    .put("pic", PIC_MIC)
                    .put("picDark", PIC_MIC);

            // A running count-up timer. HyperOS updates it without more
            // notifications; timerSystemCurrent is this device's clock sample.
            JSONObject timer = new JSONObject()
                    .put("timerType", 1)
                    .put("timerWhen", since)
                    .put("timerSystemCurrent", now);

            JSONObject left = new JSONObject()
                    .put("type", 1)
                    .put("picInfo", pic)
                    .put("textInfo", new JSONObject()
                            .put("title", heading)
                            .put("showHighlightColor", false));
            JSONObject island = new JSONObject()
                    .put("islandProperty", 2)
                    .put("islandTimeout", ISLAND_TIMEOUT_SECONDS)
                    .put("dismissIsland", false)
                    .put("bigIslandArea", new JSONObject()
                            .put("imageTextInfoLeft", left)
                            .put("sameWidthDigitInfo", new JSONObject()
                                    .put("showHighlightColor", false)
                                    .put("timerInfo", timer)))
                    .put("smallIslandArea", new JSONObject().put("picInfo", pic));

            JSONObject chat = new JSONObject()
                    .put("type", 1)
                    .put("picProfile", PIC_MIC)
                    .put("picProfileDark", PIC_MIC)
                    .put("title", heading);
            if (since > 0) {
                // The timer takes the secondary line in place of content.
                chat.put("timerInfo", timer);
            } else if (!server.isEmpty()) {
                chat.put("content", server);
            }

            JSONObject param = new JSONObject()
                    .put("protocol", 1)
                    .put("business", "voip")
                    .put("updatable", true)
                    // Start in the summary and keep updates from opening the
                    // island by themselves, as a Live Activity updates quietly.
                    .put("islandFirstFloat", false)
                    .put("enableFloat", false)
                    // Without the Super Island grant, keep the ordinary call
                    // notification rather than hiding it.
                    .put("filterWhenNoPermission", false)
                    .put("reopen", "reopen")
                    .put("timeout", 720)
                    .put("ticker", heading)
                    .put("aodTitle", heading)
                    .put("aodPic", PIC_MIC)
                    .put("tickerPic", PIC_MIC)
                    .put("chatInfo", chat)
                    .put("param_island", island);

            JSONArray actions = new JSONArray();
            if (hasMic) {
                actions.put(new JSONObject().put("type", 0).put("action", ACTION_MIC));
            }
            if (hasLeave) {
                actions.put(new JSONObject().put("type", 0).put("action", ACTION_LEAVE));
            }
            if (actions.length() > 0) {
                param.put("actions", actions);
            }
            return new JSONObject().put("param_v2", param).toString();
        } catch (JSONException e) {
            // Every key and value put above is a string, number or boolean.
            throw new AssertionError(e);
        }
    }
}
