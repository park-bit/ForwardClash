package dev.forwardclash.sync;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;

/**
 * Persistent safety net for phones that drop BOOT_COMPLETED or stop background
 * apps overnight. Unlike an alarm, a persisted job is re-armed by the system
 * itself after a reboot or an app update, so the bridge comes back without the
 * user opening anything.
 */
public class KeepAliveJobService extends JobService {
    private static final int JOB_ID = 4101;
    private static final long INTERVAL_MS = 15 * 60 * 1000L;
    private static final long FLEX_MS = 5 * 60 * 1000L;

    static void schedule(Context context) {
        JobScheduler scheduler = context.getSystemService(JobScheduler.class);
        if (scheduler == null) {
            return;
        }
        try {
            if (scheduler.getPendingJob(JOB_ID) != null) {
                return;
            }
            JobInfo job = new JobInfo.Builder(
                    JOB_ID, new ComponentName(context, KeepAliveJobService.class))
                    .setPersisted(true)
                    .setPeriodic(INTERVAL_MS, FLEX_MS)
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                    .build();
            scheduler.schedule(job);
        } catch (Exception ignored) {
            // Some ROMs cap the number of jobs; the alarm watchdog still runs.
        }
    }

    @Override
    public boolean onStartJob(JobParameters params) {
        SelfHeal.ensureEverything(this);
        jobFinished(params, false);
        return false;
    }

    @Override
    public boolean onStopJob(JobParameters params) {
        return false;
    }
}
