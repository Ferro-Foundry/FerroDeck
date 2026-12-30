package com.eadxmz.ferrodeck;

import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;

/** Thin NotificationListenerService shim for media/DND permission binding. */
public class MediaWatchService extends NotificationListenerService {
    @Override public void onNotificationPosted(StatusBarNotification sbn) { }
    @Override public void onNotificationRemoved(StatusBarNotification sbn) { }
}
