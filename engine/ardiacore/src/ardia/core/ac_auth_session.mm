#include "ardia/core/ac_auth_session.h"

#import <AuthenticationServices/AuthenticationServices.h>
#import <Foundation/Foundation.h>

#include <optional>
#include <string>

#include "base/auto_reset.h"
#include "base/strings/sys_string_conversions.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/mac/auth_session_request.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "ardia/core/ac_launch_switches.h"
#include "ardia/core/ac_lifetime.h"
#import "ardia/core/ardiacore_internal.h"
#include "net/base/apple/url_conversions.h"
#include "url/gurl.h"

namespace ardiacore {

namespace {

constexpr NSUInteger kMostWaitingRequests = 16;

bool g_starting_auth_session = false;

NSMutableArray<ASWebAuthenticationSessionRequest*>* WaitingRequests() {
  static NSMutableArray* waiting = [[NSMutableArray alloc] init];
  return waiting;
}

void Refuse(ASWebAuthenticationSessionRequest* request,
            ASWebAuthenticationSessionErrorCode code) {
  [request cancelWithError:[NSError errorWithDomain:ASWebAuthenticationSessionErrorDomain
                                               code:code
                                           userInfo:nil]];
}

bool OpensAWebPage(ASWebAuthenticationSessionRequest* request) {
  const GURL url = net::GURLWithNSURL(request.URL);
  return url.is_valid() && url.SchemeIsHTTPOrHTTPS() && url.has_host();
}

bool WatchesAnAppScheme(ASWebAuthenticationSessionRequest* request) {
  if (@available(macOS 14.4, *)) {
    return request.callback != nil;
  }
  const std::optional<std::string> scheme = AuthSessionRequest::CanonicalizeScheme(
      base::SysNSStringToUTF8(request.callbackURLScheme));
  return scheme && !scheme->empty() && *scheme != "http" && *scheme != "https";
}

Profile* ProfileForSignIn() {
  if (!g_browser_process || !g_browser_process->profile_manager()) {
    return nullptr;
  }
  Profile* profile = ProfileManager::GetLastUsedProfileIfLoaded();
  profile = profile ? profile->GetOriginalProfile() : nullptr;
  return profile && !IsProfileDying(profile) && !IsProfileDeleting(profile)
             ? profile
             : nullptr;
}

}

bool StartingAuthSession() {
  return g_starting_auth_session;
}

void StartWaitingAuthSessions() {
  while (WaitingRequests().count) {
    Profile* profile = ProfileForSignIn();
    if (!profile && !IsQuitting()) {
      return;
    }
    ASWebAuthenticationSessionRequest* request = WaitingRequests().firstObject;
    [WaitingRequests() removeObjectAtIndex:0];
    if (IsQuitting()) {
      Refuse(request, ASWebAuthenticationSessionErrorCodeCanceledLogin);
      continue;
    }
    const base::AutoReset<bool> starting(&g_starting_auth_session, true);
    AuthSessionRequest::StartNewAuthSession(request, profile);
  }
}

}

@interface ACAuthSessionHandler
    : NSObject <ASWebAuthenticationSessionWebBrowserSessionHandling>
@end

@implementation ACAuthSessionHandler

- (void)beginHandlingWebAuthenticationSessionRequest:
    (ASWebAuthenticationSessionRequest*)request {
  dispatch_async(dispatch_get_main_queue(), ^{
    if (!ardiacore::OpensAWebPage(request) ||
        !ardiacore::WatchesAnAppScheme(request) ||
        ardiacore::WaitingRequests().count >= ardiacore::kMostWaitingRequests) {
      ardiacore::Refuse(
          request, ASWebAuthenticationSessionErrorCodePresentationContextInvalid);
      return;
    }
    [ardiacore::WaitingRequests() addObject:request];
    ardiacore::StartWaitingAuthSessions();
  });
}

- (void)cancelWebAuthenticationSessionRequest:
    (ASWebAuthenticationSessionRequest*)request {
  dispatch_async(dispatch_get_main_queue(), ^{
    const NSUInteger waiting = [ardiacore::WaitingRequests()
        indexOfObjectPassingTest:^BOOL(ASWebAuthenticationSessionRequest* other,
                                       NSUInteger, BOOL*) {
          return [other.UUID isEqual:request.UUID];
        }];
    if (waiting == NSNotFound) {
      AuthSessionRequest::CancelAuthSession(request);
      return;
    }
    [ardiacore::WaitingRequests() removeObjectAtIndex:waiting];
    ardiacore::Refuse(request, ASWebAuthenticationSessionErrorCodeCanceledLogin);
  });
}

@end

namespace ardiacore {

void InstallAuthSessionHandler() {
  if (BackgroundInstance() && !TestFlag("authSession")) {
    return;
  }
  static ACAuthSessionHandler* handler = [[ACAuthSessionHandler alloc] init];
  ASWebAuthenticationSessionWebBrowserSessionManager.sharedManager.sessionHandler =
      handler;
}

}
