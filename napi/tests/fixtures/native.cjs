class ServiceIdentity {}
module.exports = {
  ServiceIdentity,
  getNetworkContext: () => ({ online: true }),
  fileToDataUrl: () => {
    throw new Error("file not found");
  },
  runServiceLifecycleElevated: async () => "completed",
};
// N-API functions can be non-enumerable and non-configurable.
Object.defineProperty(module.exports, "isRunningAsAdmin", { value: () => false });
Object.defineProperty(module.exports, "stopCoreProcess", {
  value: () => {
    throw new Error("expected the diagnostic binding");
  },
});
module.exports.stopCoreProcessWithDiagnostic = async ({ pid }) => {
  if (pid === 3888)
    return {
      stopped: false,
      diagnostic: "pid=3888, result=identity_mismatch, reason=snapshot_image_name_mismatch",
    };
  if (pid === 1234)
    throw new Error("TerminateProcess failed: pid=1234, result=termination_permission_denied, win32_error=5");
  return { stopped: true };
};
