#import <ServiceManagement/ServiceManagement.h>
#import <Foundation/Foundation.h>

// Query (-1), unregister (0) or register (1) the installed main app only.
int bridge_login(int action) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            if (![[NSBundle mainBundle].bundlePath.pathExtension isEqualToString:@"app"]) return -1;
            SMAppService *service = SMAppService.mainAppService;
            NSError *error = nil;
            if (action == 1 && ![service registerAndReturnError:&error]) return -1;
            if (action == 0 && ![service unregisterAndReturnError:&error]) return -1;
            switch (service.status) {
                case SMAppServiceStatusEnabled: return 1;
                case SMAppServiceStatusNotRegistered: return 0;
                case SMAppServiceStatusRequiresApproval: return 2;
                default: return -1;
            }
        }
        return -1;
    }
}
