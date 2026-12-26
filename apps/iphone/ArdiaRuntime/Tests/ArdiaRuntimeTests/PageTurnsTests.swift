import Testing

@Suite("Suites that load pages take turns", .timeLimit(.minutes(1)))
struct PageTurnsTests {
  @Test("Clearing website data waits for every page suite, and later ones wait for it")
  func clearingRunsAlone() async {
    let turns = PageTurns(slots: 2)
    var running: [String] = [], order: [String] = []
    func run(_ name: String, _ needs: Int) -> Task<Void, Never> {
      Task {
        await turns.take(needs)
        running.append(name)
        order.append(name)
        #expect(running.count <= 2 && (needs == 1 || running == [name]))
        for _ in 0..<20 { await Task.yield() }
        running.removeAll { $0 == name }
        turns.giveBack(needs)
      }
    }
    let all = [run("a", 1), run("b", 1), run("c", 1), run("clear", 2), run("d", 1), run("e", 1)]
    for one in all { await one.value }
    #expect(order == ["a", "b", "c", "clear", "d", "e"])
    #expect(running.isEmpty)
  }

  @Test("A page suite that comes while clearing waits doesn't overtake it")
  func nobodyOvertakes() async {
    let turns = PageTurns(slots: 2)
    var order: [String] = []
    func settle() async { for _ in 0..<20 { await Task.yield() } }
    func come(_ name: String, _ needs: Int) async {
      Task {
        await turns.take(needs)
        order.append(name)
      }
      await settle()
    }
    await turns.take(1)
    await turns.take(1)
    await come("clear", 2)
    turns.giveBack(1)
    await come("late", 1)
    #expect(order.isEmpty)
    turns.giveBack(1)
    await settle()
    #expect(order == ["clear"])
    turns.giveBack(2)
    await settle()
    #expect(order == ["clear", "late"])
  }
}
