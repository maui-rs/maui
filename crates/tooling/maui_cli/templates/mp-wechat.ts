// Called by the Rust service in mod.rs.
export function operatingSystem(): string {
  return typeof wx.getDeviceInfo === 'function'
    ? wx.getDeviceInfo().platform
    : wx.getSystemInfoSync().platform
}
