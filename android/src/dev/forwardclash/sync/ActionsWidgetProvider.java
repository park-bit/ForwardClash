package dev.forwardclash.sync;

import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.Context;
import android.content.Intent;
import android.widget.RemoteViews;

/** Home screen Quick Actions widget: Send Clipboard, Send Files, Mirror, Remote. */
public class ActionsWidgetProvider extends AppWidgetProvider {
    @Override
    public void onUpdate(Context context, AppWidgetManager appWidgetManager, int[] appWidgetIds) {
        for (int widgetId : appWidgetIds) {
            RemoteViews views = new RemoteViews(context.getPackageName(), R.layout.widget_actions);

            views.setOnClickPendingIntent(R.id.w_clip, activityPi(context, 10,
                    new Intent(context, ClipCaptureActivity.class)));
            views.setOnClickPendingIntent(R.id.w_files, activityPi(context, 11,
                    new Intent(context, PickFilesActivity.class)));
            views.setOnClickPendingIntent(R.id.w_mirror, servicePi(context, 12,
                    new Intent(context, SyncService.class).setAction(SyncService.ACTION_MIRROR)));
            views.setOnClickPendingIntent(R.id.w_remote, activityPi(context, 13,
                    new Intent(context, RemoteActivity.class)));

            appWidgetManager.updateAppWidget(widgetId, views);
        }
    }

    private static PendingIntent activityPi(Context ctx, int req, Intent intent) {
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        return PendingIntent.getActivity(ctx, req, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }

    private static PendingIntent servicePi(Context ctx, int req, Intent intent) {
        return PendingIntent.getService(ctx, req, intent,
                PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
    }
}
