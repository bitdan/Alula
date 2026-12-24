/// Where connections and everything that follows from them run, apart from the interface. The classes in
/// here are written for one thread; this makes the compiler check it. On Android the app takes care of it.
@globalActor
public actor LogicActor {
    public static let shared = LogicActor()
}
