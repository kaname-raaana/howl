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
 * The expanded island, lock screen and notification card use template 17
 * (new image-text + recognition graphic 1 + button component 4):
 * iconTextInfo + textButton, on a black card. That gives the small state
 * mic, the channel and server, and two labelled pills - the iOS call card's
 * arrangement. Template 17 is OS3-only, which is why the caller attaches
 * this only on protocol 3 and later. The big and small summary use template
 * 6 (image-text 1 + equal-width digits): imageTextInfoLeft + sameWidthDigitInfo.
 */
final class CallIsland {
    static final String PARAM = "miui.focus.param";
    static final String ACTIONS = "miui.focus.actions";
    static final String PICS = "miui.focus.pics";

    static final String ACTION_MIC = "miui.focus.action_mic";
    static final String ACTION_LEAVE = "miui.focus.action_leave";
    static final String PIC_MIC = "miui.focus.pic_mic";
    static final String PIC_LEAVE = "miui.focus.pic_leave";

    private static final String TITLE_COLOR = "#F8F8F0";
    private static final String CONTENT_COLOR = "#B8B8BD";
    private static final String MUTE_BUTTON_COLOR = "#2C2C2E";
    private static final String MUTE_BUTTON_TEXT = "#FFFFFF";
    private static final String LEAVE_BUTTON_COLOR = "#FF6961";
    private static final String LEAVE_BUTTON_TEXT = "#330A07";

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
     * @param micLabel the microphone button's label, or null for no button
     * @param leaveLabel the leave button's label, or null for no button
     */
    static String param(
            String heading, String server, long since, long now,
            String micLabel, String leaveLabel) {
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

            JSONObject text = new JSONObject()
                    .put("animIconInfo", new JSONObject()
                            .put("type", 0)
                            .put("src", PIC_MIC)
                            .put("srcDark", PIC_MIC))
                    .put("title", heading)
                    .put("colorTitle", TITLE_COLOR)
                    .put("colorTitleDark", TITLE_COLOR);
            if (!server.isEmpty()) {
                text.put("content", server)
                        .put("colorContent", CONTENT_COLOR)
                        .put("colorContentDark", CONTENT_COLOR);
            }

            // Button component 4: text buttons with their own icon, label
            // and fill colour, replacing the icon-only action row.
            JSONArray buttons = new JSONArray();
            if (micLabel != null && !micLabel.isEmpty()) {
                buttons.put(button(
                        micLabel, PIC_MIC, MUTE_BUTTON_COLOR, MUTE_BUTTON_TEXT,
                        ACTION_MIC));
            }
            if (leaveLabel != null && !leaveLabel.isEmpty()) {
                buttons.put(button(
                        leaveLabel, PIC_LEAVE, LEAVE_BUTTON_COLOR, LEAVE_BUTTON_TEXT,
                        ACTION_LEAVE));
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
                    // A full black card, instead of the wallpaper-tinted
                    // default, and white text to match the iOS call activity.
                    .put("bgInfo", new JSONObject()
                            .put("type", 1)
                            .put("colorBg", "#000000"))
                    .put("iconTextInfo", text)
                    .put("param_island", island);

            if (buttons.length() > 0) {
                param.put("textButton", buttons);
            }
            return new JSONObject().put("param_v2", param).toString();
        } catch (JSONException e) {
            // Every key and value put above is a string, number or boolean.
            throw new AssertionError(e);
        }
    }

    private static JSONObject button(
            String label, String icon, String background, String foreground,
            String action) throws JSONException {
        return new JSONObject()
                .put("type", 1)
                .put("actionTitle", label)
                .put("actionIcon", icon)
                .put("actionIconDark", icon)
                .put("actionBgColor", background)
                .put("actionBgColorDark", background)
                .put("actionTitleColor", foreground)
                .put("actionTitleColorDark", foreground)
                // The bundle entry named by action holds the PendingIntent;
                // actionIntent is set the same way HyperIsland-ToolKit does.
                .put("actionIntentType", 1)
                .put("actionIntent", action)
                .put("action", action);
    }
}
