package dev.forwardclash.sync;

import android.app.Activity;
import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.util.StateSet;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.TextView;

/**
 * Shared Android tokens and programmatic widgets from DESIGN.md.
 * Keep every colour, radius, size and state in this one place so the
 * companion screens stay consistent.
 */
final class Ui {
    // Colour tokens
    static final int BASE = 0xFF0B0D10;
    static final int SURFACE = 0xFF13161C;
    static final int RAISED = 0xFF262B36;
    static final int HAIRLINE = 0x14FFFFFF; // rgb(255 255 255 / 8%)
    static final int TEXT = 0xFFE8EFF3;
    static final int TEXT_SECONDARY = 0xFFAEBAC4;
    static final int TEXT_MUTED = 0xFF99A8B3;
    static final int ACCENT = 0xFFE7A6C4;
    static final int ACCENT_HOVER = 0xFFF3C9DC;
    static final int ACCENT_STRONG = 0xFFB45C7E;
    static final int ACCENT_INK = 0xFF2B1119;
    static final int DANGER = 0xFFE4776B;
    static final int WARN = 0xFFE2B36A;
    static final int ACCENT_TINT = 0x1FE7A6C4; // accent at 12%
    static final int ACCENT_TINT_PRESSED = 0x33E7A6C4; // accent at 20%
    static final int DANGER_TINT = 0x1FE4776B;

    // Space and shape
    static final int RADIUS_CARD = 18;
    static final int RADIUS_CONTROL = 11;
    static final int RADIUS_CHIP = 9;
    static final int TOUCH = 44;
    static final int GAP = 6;

    // Button kinds
    static final int STYLE_PRIMARY = 0;
    static final int STYLE_GHOST = 1;
    static final int STYLE_DANGER = 2;
    static final int STYLE_TILE = 3;

    private Ui() {}

    static int dp(Context context, float value) {
        return Math.round(value * context.getResources().getDisplayMetrics().density);
    }

    static Typeface weight(int weight) {
        Typeface base = Typeface.create(Typeface.SANS_SERIF, Typeface.NORMAL);
        return Typeface.create(base, weight, false);
    }

    static void styleWindow(Activity activity) {
        Window window = activity.getWindow();
        window.setStatusBarColor(BASE);
        window.setNavigationBarColor(BASE);
        View decor = window.getDecorView();
        decor.setSystemUiVisibility(decor.getSystemUiVisibility()
                & ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR
                & ~View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
    }

    // ------------------------------------------------------------------ type

    static TextView title(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT);
        view.setTextSize(24f);
        view.setTypeface(weight(600));
        view.setLineSpacing(0f, 1.25f);
        return view;
    }

    static TextView heading(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT);
        view.setTextSize(14.5f);
        view.setTypeface(weight(600));
        view.setLineSpacing(0f, 1.25f);
        return view;
    }

    static TextView body(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT);
        view.setTextSize(13f);
        view.setTypeface(weight(400));
        view.setLineSpacing(0f, 1.45f);
        return view;
    }

    static TextView label(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT_SECONDARY);
        view.setTextSize(12.5f);
        view.setTypeface(weight(500));
        return view;
    }

    static TextView caption(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT_SECONDARY);
        view.setTextSize(11.5f);
        view.setTypeface(weight(400));
        view.setLineSpacing(0f, 1.45f);
        return view;
    }

    static TextView mono(Context context, String text) {
        TextView view = new TextView(context);
        view.setText(text);
        view.setTextColor(TEXT_SECONDARY);
        view.setTextSize(11.5f);
        view.setTypeface(Typeface.MONOSPACE);
        return view;
    }

    static TextView errorText(Context context) {
        TextView view = new TextView(context);
        view.setTextColor(DANGER);
        view.setTextSize(11.5f);
        view.setTypeface(weight(400));
        view.setLineSpacing(0f, 1.45f);
        view.setPadding(0, dp(context, 4), 0, 0);
        view.setVisibility(View.GONE);
        view.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        return view;
    }

    // --------------------------------------------------------------- surfaces

    static GradientDrawable shape(Context context, int fill, int stroke, int radiusDp, int strokeDp) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setShape(GradientDrawable.RECTANGLE);
        drawable.setColor(fill);
        drawable.setCornerRadius(dp(context, radiusDp));
        if (strokeDp > 0) {
            drawable.setStroke(Math.max(1, dp(context, strokeDp)), stroke);
        }
        return drawable;
    }

    static GradientDrawable cardBackground(Context context) {
        return shape(context, SURFACE, HAIRLINE, RADIUS_CARD, 1);
    }

    static GradientDrawable raisedBackground(Context context) {
        return shape(context, RAISED, HAIRLINE, RADIUS_CONTROL, 1);
    }

    static GradientDrawable chipBackground(Context context) {
        return shape(context, ACCENT_TINT, ACCENT, RADIUS_CHIP, 1);
    }

    static StateListDrawable padBackground(Context context) {
        StateListDrawable states = new StateListDrawable();
        int radius = RADIUS_CARD;
        states.addState(new int[]{android.R.attr.state_pressed},
                shape(context, RAISED, HAIRLINE, radius, 1));
        states.addState(new int[]{android.R.attr.state_focused},
                shape(context, SURFACE, ACCENT, radius, 2));
        states.addState(StateSet.WILD_CARD,
                shape(context, SURFACE, HAIRLINE, radius, 1));
        return states;
    }

    // ---------------------------------------------------------------- buttons

    static Button button(Context context, String label, int style) {
        Button button = new Button(context);
        button.setText(label);
        button.setAllCaps(false);
        button.setTextSize(13f);
        button.setTypeface(weight(500));
        button.setGravity(Gravity.CENTER);
        button.setStateListAnimator(null);
        button.setElevation(0f);
        button.setMinimumHeight(dp(context, TOUCH));
        button.setPadding(dp(context, 16), dp(context, 10), dp(context, 16), dp(context, 10));
        button.setBackgroundTintList(null);
        applyButtonStyle(button, style);
        return button;
    }

    static Button compactButton(Context context, String label, int style) {
        Button button = button(context, label, style);
        button.setPadding(dp(context, 8), dp(context, 10), dp(context, 8), dp(context, 10));
        button.setMaxLines(1);
        return button;
    }

    static void applyButtonStyle(Button button, int style) {
        Context context = button.getContext();
        button.setBackgroundTintList(null);
        button.setBackground(buttonDrawable(context, style));
        button.setTextColor(buttonTextColors(style));
    }

    static void setButtonKind(Button button, int style) {
        button.setTag(style);
        applyButtonStyle(button, style);
    }

    private static StateListDrawable buttonDrawable(Context context, int style) {
        StateListDrawable states = new StateListDrawable();
        int radius = RADIUS_CONTROL;
        int disabled = -android.R.attr.state_enabled;
        int pressed = android.R.attr.state_pressed;
        int focused = android.R.attr.state_focused;
        int selected = android.R.attr.state_selected;

        if (style == STYLE_PRIMARY) {
            states.addState(new int[]{disabled}, shape(context, RAISED, HAIRLINE, radius, 1));
            states.addState(new int[]{focused}, shape(context, ACCENT, ACCENT_HOVER, radius, 2));
            states.addState(new int[]{pressed}, shape(context, ACCENT_HOVER, ACCENT_HOVER, radius, 1));
            states.addState(StateSet.WILD_CARD, shape(context, ACCENT, ACCENT, radius, 1));
            return states;
        }
        if (style == STYLE_DANGER) {
            states.addState(new int[]{disabled}, shape(context, RAISED, HAIRLINE, radius, 1));
            states.addState(new int[]{focused}, shape(context, DANGER, ACCENT_HOVER, radius, 2));
            states.addState(new int[]{pressed}, shape(context, DANGER, ACCENT_INK, radius, 2));
            states.addState(StateSet.WILD_CARD, shape(context, DANGER, DANGER, radius, 1));
            return states;
        }

        int idleFill = style == STYLE_TILE ? SURFACE : 0x00000000;
        states.addState(new int[]{disabled}, shape(context, RAISED, HAIRLINE, radius, 1));
        states.addState(new int[]{selected, pressed},
                shape(context, ACCENT_TINT_PRESSED, ACCENT, radius, 1));
        states.addState(new int[]{selected, focused},
                shape(context, ACCENT_TINT, ACCENT, radius, 2));
        states.addState(new int[]{selected},
                shape(context, ACCENT_TINT, ACCENT, radius, 1));
        states.addState(new int[]{focused}, shape(context, idleFill, ACCENT, radius, 2));
        states.addState(new int[]{pressed}, shape(context, RAISED, HAIRLINE, radius, 1));
        states.addState(StateSet.WILD_CARD, shape(context, idleFill, HAIRLINE, radius, 1));
        return states;
    }

    private static ColorStateList buttonTextColors(int style) {
        int[][] states = {
                new int[]{-android.R.attr.state_enabled},
                new int[]{}
        };
        int[] colors;
        if (style == STYLE_PRIMARY || style == STYLE_DANGER) {
            colors = new int[]{TEXT_MUTED, ACCENT_INK};
        } else {
            int idle = style == STYLE_TILE ? TEXT : TEXT_SECONDARY;
            states = new int[][]{
                    new int[]{-android.R.attr.state_enabled},
                    new int[]{android.R.attr.state_selected},
                    new int[]{android.R.attr.state_pressed},
                    new int[]{android.R.attr.state_focused},
                    new int[]{}
            };
            colors = new int[]{TEXT_MUTED, ACCENT, TEXT, TEXT, idle};
        }
        return new ColorStateList(states, colors);
    }

    // ----------------------------------------------------------------- fields

    static StateListDrawable fieldBackground(Context context, boolean error) {
        StateListDrawable states = new StateListDrawable();
        int radius = RADIUS_CONTROL;
        int disabled = -android.R.attr.state_enabled;
        int focused = android.R.attr.state_focused;
        int border = error ? DANGER : HAIRLINE;
        states.addState(new int[]{disabled}, shape(context, SURFACE, HAIRLINE, radius, 1));
        states.addState(new int[]{focused}, shape(context, RAISED, error ? DANGER : ACCENT, radius, 2));
        states.addState(StateSet.WILD_CARD, shape(context, RAISED, border, radius, 1));
        return states;
    }

    static void styleField(EditText input) {
        Context context = input.getContext();
        input.setTextColor(TEXT);
        input.setHintTextColor(TEXT_MUTED);
        input.setTextSize(13f);
        input.setTypeface(weight(400));
        input.setGravity(Gravity.CENTER_VERTICAL);
        input.setMinimumHeight(dp(context, TOUCH));
        input.setBackgroundTintList(null);
        input.setBackground(fieldBackground(context, false));
        input.setPadding(dp(context, 12), dp(context, 10), dp(context, 12), dp(context, 10));
    }

    static void setFieldError(EditText input, TextView errorView, String message) {
        Context context = input.getContext();
        boolean hasError = message != null && !message.isEmpty();
        if (input != null) {
            input.setBackgroundTintList(null);
            input.setBackground(fieldBackground(context, hasError));
            input.setPadding(dp(context, 12), dp(context, 10), dp(context, 12), dp(context, 10));
        }
        if (errorView != null) {
            if (hasError) {
                errorView.setText(message);
                errorView.setVisibility(View.VISIBLE);
            } else {
                errorView.setText("");
                errorView.setVisibility(View.GONE);
            }
        }
    }

    static void styleCheckBox(CheckBox box) {
        Context context = box.getContext();
        box.setTextColor(TEXT);
        box.setTextSize(13f);
        box.setTypeface(weight(400));
        box.setLineSpacing(0f, 1.45f);
        box.setMinimumHeight(dp(context, TOUCH));
        box.setGravity(Gravity.CENTER_VERTICAL);
        box.setPadding(0, dp(context, 4), 0, dp(context, 4));
        box.setButtonTintList(new ColorStateList(
                new int[][]{
                        new int[]{-android.R.attr.state_enabled},
                        new int[]{android.R.attr.state_checked, android.R.attr.state_pressed},
                        new int[]{android.R.attr.state_checked},
                        new int[]{android.R.attr.state_pressed},
                        new int[]{}
                },
                new int[]{TEXT_MUTED, ACCENT_HOVER, ACCENT, TEXT, TEXT_SECONDARY}));
    }
}
