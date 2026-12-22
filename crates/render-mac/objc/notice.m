// System notifications for the desktop app.
#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>
#import <stdatomic.h>

typedef void (*FDNoticeClicked)(void);
static _Atomic(FDNoticeClicked) gClicked;

@interface FastDeskNoticeDelegate : NSObject <UNUserNotificationCenterDelegate>
@end
@implementation FastDeskNoticeDelegate
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done {
    done(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList |
         UNNotificationPresentationOptionSound);
}
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
    didReceiveNotificationResponse:(UNNotificationResponse *)response
             withCompletionHandler:(void (^)(void))done {
    FDNoticeClicked clicked = atomic_load(&gClicked);
    if (clicked && [response.actionIdentifier isEqualToString:UNNotificationDefaultActionIdentifier]) clicked();
    done();
}
@end

// The notification center throws when the program is not an app bundle.
static UNUserNotificationCenter *fd_notice_center(void) {
    if (!NSBundle.mainBundle.bundleIdentifier || ![NSBundle.mainBundle.bundlePath hasSuffix:@".app"]) return nil;
    return UNUserNotificationCenter.currentNotificationCenter;
}

void fastdesk_mac_notice_prepare(FDNoticeClicked clicked) {
    static FastDeskNoticeDelegate *delegate;
    atomic_store(&gClicked, clicked);
    UNUserNotificationCenter *center = fd_notice_center();
    if (!center) return;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ delegate = [FastDeskNoticeDelegate new]; });
    center.delegate = delegate;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound
                          completionHandler:^(BOOL granted, NSError *error) {
        (void)granted;
        if (error) NSLog(@"FastDesk notifications: %@", error.localizedDescription);
    }];
}

// Returns false when the user or the system does not let the app show a notice.
bool fastdesk_mac_notice_post(const char *title, const char *body) {
    UNUserNotificationCenter *center = fd_notice_center();
    if (!center || !title || !body) return false;
    UNMutableNotificationContent *content = [UNMutableNotificationContent new];
    content.title = @(title) ?: @"FastDesk";
    content.body = @(body) ?: @"";
    content.sound = UNNotificationSound.defaultSound;
    __block atomic_bool shown = false;
    dispatch_semaphore_t wait = dispatch_semaphore_create(0);
    [center getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
        if (settings.authorizationStatus != UNAuthorizationStatusAuthorized ||
            settings.alertSetting != UNNotificationSettingEnabled) {
            dispatch_semaphore_signal(wait);
            return;
        }
        UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:@"join-request"
                                                                              content:content
                                                                              trigger:nil];
        [center addNotificationRequest:request withCompletionHandler:^(NSError *error) {
            atomic_store(&shown, error == nil);
            dispatch_semaphore_signal(wait);
        }];
    }];
    dispatch_semaphore_wait(wait, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
    return atomic_load(&shown);
}

void fastdesk_mac_notice_clear(void) {
    [fd_notice_center() removeDeliveredNotificationsWithIdentifiers:@[ @"join-request" ]];
}
