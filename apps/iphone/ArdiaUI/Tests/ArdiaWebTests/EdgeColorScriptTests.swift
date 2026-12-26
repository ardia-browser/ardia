#if canImport(JavaScriptCore)
import ArdiaDesign
import JavaScriptCore
import Testing
@testable import ArdiaWeb

@Suite struct EdgeColorScriptTests {
  private func page(_ setup: String) throws -> JSContext {
    let context = try #require(JSContext())
    context.evaluateScript("""
      var posted = [], timers = [], listeners = {}, observed = [], layers = [], behind = [];
      const box = (left, top, right, bottom) => ({ left, top, right, bottom });
      const full = box(0, 0, 400, 800);
      const node = (backgroundColor, position, extra) => Object.assign({ style: { backgroundColor, position, opacity: '1' }, parentElement: null, getBoundingClientRect: () => full }, extra);
      const root = { clientWidth: 400, clientHeight: 800, style: { backgroundColor: 'rgba(0, 0, 0, 0)' } };
      const body = node('rgb(255, 255, 255)', 'static');
      const document = {
        documentElement: root, body,
        elementsFromPoint: () => [...layers, body, ...behind, root],
        addEventListener: (type, handler) => { listeners[type] = handler; }
      };
      const window = {
        webkit: { messageHandlers: { ardiaEdgeColor: { postMessage: body => posted.push(body.join()) } } },
        addEventListener: (type, handler) => { listeners[type] = handler; }
      };
      const getComputedStyle = element => element.style;
      const setTimeout = handler => timers.push(handler);
      function MutationObserver(handler) { this.observe = () => { observed.push(handler); }; }
      const settle = () => { while (timers.length) timers.shift()(); };
      const black = extra => node('rgb(0, 0, 0)', 'fixed', extra);
      const clear = () => node('rgba(0, 0, 0, 0)', 'absolute');
      \(setup)
      """)
    context.evaluateScript(EdgeColorScript.source)
    context.evaluateScript("settle();")
    #expect(context.exception == nil)
    return context
  }

  private func posted(_ context: JSContext) -> [String] {
    context.evaluateScript("posted").toArray() as? [String] ?? []
  }

  @Test(arguments: [
    "layers = [black()];",
    "layers = [clear(), black()];",
    "layers = [node('rgb(0, 0, 0)', 'absolute', { parentElement: black() })];",
    "behind = [black()];",
  ])
  func `a fixed layer over the whole page gives its colour`(setup: String) throws {
    #expect(posted(try page(setup)) == ["0,0,0"])
  }

  @Test(arguments: [
    "",
    "behind = [black()]; root.style.backgroundColor = 'rgb(255, 255, 255)';",
    "layers = [node('rgb(0, 0, 0)', 'static')];",
    "layers = [black({ getBoundingClientRect: () => box(0, 0, 400, 60) })];",
    "layers = [black({ getBoundingClientRect: () => box(40, 0, 360, 800) })];",
    "layers = [node('rgba(0, 0, 0, 0.5)', 'fixed')];",
    "layers = [node('color(srgb 0 0 0)', 'fixed'), black()];",
  ])
  func `an ordinary page, a header, a dialog or a dimmed backdrop keeps the page's colour`(setup: String) throws {
    #expect(posted(try page(setup)).isEmpty)
  }

  @Test func `the colour follows the layer as it opens and closes and is sent once`() throws {
    let context = try page("")
    context.evaluateScript("layers = [black()]; observed[0](); observed[0](); settle(); listeners.playing(); settle();")
    #expect(posted(context) == ["0,0,0"])
    context.evaluateScript("layers = []; observed[1](); settle();")
    #expect(posted(context) == ["0,0,0", ""])
  }

  @Test func `a page brought back from history sends its colour again`() throws {
    let context = try page("layers = [black()];")
    context.evaluateScript("listeners.pageshow(); settle();")
    #expect(posted(context) == ["0,0,0", "0,0,0"])
  }

  @Test func `Night Shade keeps its own colour when a layer opens or closes`() {
    let shade = RGB(hex: 0x292929), black = RGB(red: 0, green: 0, blue: 0)
    #expect(EdgeColorScript.shown(layer: black, nightShade: shade) == shade)
    #expect(EdgeColorScript.shown(layer: nil, nightShade: shade) == shade)
    #expect(EdgeColorScript.shown(layer: black, nightShade: nil) == black)
    #expect(EdgeColorScript.shown(layer: nil, nightShade: nil) == nil)
  }

  @Test func `only three channels in range make a colour`() {
    #expect(EdgeColorScript.color([0, 0, 0] as [Double]) == RGB(red: 0, green: 0, blue: 0))
    #expect(EdgeColorScript.color([255, 0, 255] as [Double]) == RGB(red: 1, green: 0, blue: 1))
    for body in [[], [0, 0], [0, 0, 0, 0], [-1, 0, 0], [256, 0, 0], [Double.nan, 0, 0]] as [[Double]] {
      #expect(EdgeColorScript.color(body) == nil)
    }
    #expect(EdgeColorScript.color("black") == nil)
  }
}
#endif
