import Foundation

@_cdecl("__SYMBOL__")
public func systemMajorVersion() -> Int32 {
    Int32(ProcessInfo.processInfo.operatingSystemVersion.majorVersion)
}
