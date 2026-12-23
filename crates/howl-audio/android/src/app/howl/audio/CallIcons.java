package app.howl.audio;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PorterDuff;
import android.graphics.PorterDuffXfermode;
import android.graphics.RectF;
import android.graphics.drawable.Icon;

/**
 * The Super Island's pictures, drawn here so it does not inherit the
 * platform's old notification glyphs. Each is a 256 px bitmap on
 * transparent ground. The mic follows the call state, as iOS's call
 * controls do: coral when muted, green when open.
 */
final class CallIcons {
    private static final int SIZE = 256;
    private static final int CREAM = Color.rgb(248, 248, 240);
    private static final int GREEN = Color.rgb(50, 215, 75);
    private static final int CORAL = Color.rgb(255, 105, 97);
    private static final int DARK_RED = Color.rgb(51, 10, 7);

    private static volatile Icon mic;
    private static volatile Icon micOff;
    private static volatile Icon leave;
    private static volatile Icon leaveAction;

    private CallIcons() {}

    /** A microphone, crossed out while the microphone is muted. */
    static Icon mic(boolean muted) {
        if (muted) {
            Icon icon = micOff;
            if (icon == null) {
                micOff = icon = Icon.createWithBitmap(drawMic(true, CORAL));
            }
            return icon;
        }
        Icon icon = mic;
        if (icon == null) {
            mic = icon = Icon.createWithBitmap(drawMic(false, GREEN));
        }
        return icon;
    }

    /** The cream hang-up handset for the ordinary notification. */
    static Icon leave() {
        Icon icon = leave;
        if (icon == null) {
            leave = icon = Icon.createWithBitmap(drawLeave(CREAM));
        }
        return icon;
    }

    /** The dark handset on the coral Leave voice pill. */
    static Icon leaveAction() {
        Icon icon = leaveAction;
        if (icon == null) {
            leaveAction = icon = Icon.createWithBitmap(drawLeave(DARK_RED));
        }
        return icon;
    }

    private static Paint fill(int color) {
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(color);
        p.setStyle(Paint.Style.FILL);
        return p;
    }

    private static Paint stroke(int color, float width) {
        Paint p = fill(color);
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeWidth(width);
        p.setStrokeCap(Paint.Cap.ROUND);
        p.setStrokeJoin(Paint.Join.ROUND);
        return p;
    }

    private static Bitmap blank() {
        return Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888);
    }

    private static Bitmap drawMic(boolean muted, int color) {
        Bitmap bitmap = blank();
        Canvas canvas = new Canvas(bitmap);
        canvas.drawRoundRect(new RectF(94, 38, 162, 148), 34, 34, fill(color));
        Paint line = stroke(color, 18);
        canvas.drawArc(new RectF(62, 76, 194, 176), 15, 150, false, line);
        canvas.drawLine(128, 176, 128, 214, line);
        canvas.drawLine(90, 216, 166, 216, line);
        if (muted) {
            Paint cut = stroke(Color.TRANSPARENT, 28);
            cut.setXfermode(new PorterDuffXfermode(PorterDuff.Mode.CLEAR));
            canvas.drawLine(52, 40, 204, 214, cut);
        }
        return bitmap;
    }

    private static Bitmap drawLeave(int color) {
        Bitmap bitmap = blank();
        Canvas canvas = new Canvas(bitmap);
        // Google's Material Symbols "call_end" handset, scaled from 24 to 256.
        // Apache-2.0; see crates/howl-audio/android/LICENSE-MaterialSymbols.txt.
        Path path = new Path();
        path.moveTo(128.0f, 101.0f);
        path.cubicTo(113.6f, 101.0f, 99.6f, 103.2f, 86.6f, 107.5f);
        path.lineTo(86.6f, 135.4f);
        path.cubicTo(86.6f, 138.9f, 84.5f, 142.0f, 81.6f, 143.5f);
        path.cubicTo(72.7f, 147.9f, 64.7f, 153.6f, 57.6f, 160.1f);
        path.cubicTo(56.0f, 161.8f, 53.7f, 162.7f, 51.3f, 162.7f);
        path.cubicTo(48.8f, 162.7f, 46.5f, 161.7f, 44.9f, 160.0f);
        path.lineTo(22.6f, 137.7f);
        path.cubicTo(21.0f, 136.2f, 20.0f, 133.9f, 20.0f, 131.4f);
        path.cubicTo(20.0f, 128.9f, 21.0f, 126.7f, 22.6f, 125.0f);
        path.cubicTo(50.1f, 99.0f, 87.1f, 83.0f, 128.0f, 83.0f);
        path.cubicTo(168.9f, 83.0f, 205.9f, 99.0f, 233.4f, 125.0f);
        path.cubicTo(235.0f, 126.6f, 236.0f, 128.9f, 236.0f, 131.4f);
        path.cubicTo(236.0f, 133.9f, 235.0f, 136.2f, 233.4f, 137.8f);
        path.lineTo(211.1f, 160.1f);
        path.cubicTo(209.5f, 161.8f, 207.2f, 162.7f, 204.7f, 162.7f);
        path.cubicTo(202.2f, 162.7f, 200.0f, 161.8f, 198.4f, 160.2f);
        path.cubicTo(191.3f, 153.6f, 183.2f, 148.0f, 174.3f, 143.6f);
        path.cubicTo(171.4f, 142.1f, 169.3f, 139.1f, 169.3f, 135.5f);
        path.lineTo(169.3f, 107.6f);
        path.cubicTo(156.3f, 103.2f, 142.4f, 101.0f, 128.0f, 101.0f);
        path.close();
        canvas.drawPath(path, fill(color));
        return bitmap;
    }
}
