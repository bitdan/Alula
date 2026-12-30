import AlulaConnection

/// A viewer may join a download that another page started.
@LogicActor
final class PictureLoad {
    private var observers: [@LogicActor (Int) -> Void] = []
    private var results: [@LogicActor (PictureResult) -> Void] = []
    private var latest: Int?

    func join(_ progress: (@LogicActor (Int) -> Void)?, _ result: @escaping @LogicActor (PictureResult) -> Void) {
        results.append(result)
        if let progress {
            observers.append(progress)
            if let latest { progress(latest) }
        }
    }

    func report(_ percent: Int) {
        latest = percent
        for observer in observers { observer(percent) }
    }

    func finish(_ result: PictureResult) {
        for callback in results { callback(result) }
    }
}
