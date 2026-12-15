import AppKit
import AuthenticationServices

public final class CredentialProviderViewController: ASCredentialProviderViewController {
  public override func loadView() {
    self.view = NSView(frame: NSRect(x: 0, y: 0, width: 1, height: 1))
  }

  private func cancelUnsupported() {
    let error = NSError(
      domain: ASExtensionErrorDomain,
      code: ASExtensionError.failed.rawValue,
      userInfo: nil
    )
    extensionContext.cancelRequest(withError: error)
  }

  public override func prepareCredentialList(
    for serviceIdentifiers: [ASCredentialServiceIdentifier]
  ) {
    cancelUnsupported()
  }

  public override func prepareCredentialList(
    for serviceIdentifiers: [ASCredentialServiceIdentifier],
    requestParameters: ASPasskeyCredentialRequestParameters
  ) {
    cancelUnsupported()
  }

  public override func provideCredentialWithoutUserInteraction(
    for credentialRequest: any ASCredentialRequest
  ) {
    cancelUnsupported()
  }

  public override func prepareInterfaceToProvideCredential(
    for credentialRequest: any ASCredentialRequest
  ) {
    cancelUnsupported()
  }

  public override func prepareInterfaceForExtensionConfiguration() {
    extensionContext.completeExtensionConfigurationRequest()
  }
}
