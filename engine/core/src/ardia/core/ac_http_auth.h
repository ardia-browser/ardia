#ifndef ARDIA_CORE_AC_HTTP_AUTH_H_
#define ARDIA_CORE_AC_HTTP_AUTH_H_

#import <Foundation/Foundation.h>

#include <string>

class LoginHandler;

namespace content {
class WebContents;
}

namespace ardiacore {

bool HandleHttpAuth(LoginHandler* handler,
                    const std::u16string& authority,
                    const std::u16string& explanation);
void HttpAuthGone(LoginHandler* handler);
void AnswerHttpAuth(int auth_id, NSString* username, NSString* password);
void CancelHttpAuth(int auth_id);

bool HostTakesHttpAuth();
void HostHttpAuth(content::WebContents* contents, NSDictionary* state);

}

#endif
