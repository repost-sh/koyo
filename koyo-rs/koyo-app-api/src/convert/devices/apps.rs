//! A device's apps, and the acts that answer only which device they were done on.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;
use koyo_rpc::said_as;

use super::{target, target_fields};
use crate::convert::given;
use crate::ops::device::{
    DeviceApp, DeviceAppsOutput, DeviceDone, DeviceInstallInput, DeviceLaunchInput,
    DeviceOpenUrlInput, DeviceTerminateInput, Which,
};

/// The requests that name a device and nothing else, both ways.
macro_rules! which_request {
    ($($request:ident),+ $(,)?) => {
        $(
            impl TryFrom<Which> for pb::$request {
                type Error = Invalid;

                fn try_from(value: Which) -> Result<Self, Invalid> {
                    Ok(pb::$request {
                        target: target(value.device, value.pane)?,
                    })
                }
            }

            impl TryFrom<pb::$request> for Which {
                type Error = Invalid;

                fn try_from(value: pb::$request) -> Result<Self, Invalid> {
                    let (device, pane) = target_fields(value.target);
                    Ok(Which { device, pane })
                }
            }
        )+
    };
}

which_request!(CloseDeviceRequest, ListDeviceAppsRequest);

said_as!(
    DeviceDone => done in CloseDeviceResponse,
    InstallDeviceAppResponse,
    LaunchDeviceAppResponse,
    TerminateDeviceAppResponse,
    OpenUrlOnDeviceResponse,
);
said_as!(DeviceDone { device; name } in DeviceDone);

impl From<DeviceAppsOutput> for pb::ListDeviceAppsResponse {
    fn from(value: DeviceAppsOutput) -> Self {
        pb::ListDeviceAppsResponse {
            name: value.name,
            apps: (value.apps.into_iter())
                .map(|app| pb::DeviceApp {
                    name: app.name,
                    bundle: app.bundle,
                })
                .collect(),
        }
    }
}

impl TryFrom<pb::ListDeviceAppsResponse> for DeviceAppsOutput {
    type Error = Invalid;

    fn try_from(value: pb::ListDeviceAppsResponse) -> Result<Self, Invalid> {
        Ok(DeviceAppsOutput {
            name: value.name,
            apps: (value.apps.into_iter())
                .map(|app| DeviceApp {
                    name: app.name,
                    bundle: app.bundle,
                })
                .collect(),
        })
    }
}

impl TryFrom<DeviceInstallInput> for pb::InstallDeviceAppRequest {
    type Error = Invalid;

    fn try_from(value: DeviceInstallInput) -> Result<Self, Invalid> {
        Ok(pb::InstallDeviceAppRequest {
            target: target(value.device, value.pane)?,
            path: value.path,
        })
    }
}

impl TryFrom<pb::InstallDeviceAppRequest> for DeviceInstallInput {
    type Error = Invalid;

    fn try_from(value: pb::InstallDeviceAppRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceInstallInput {
            device,
            pane,
            path: value.path,
        })
    }
}

impl TryFrom<DeviceLaunchInput> for pb::LaunchDeviceAppRequest {
    type Error = Invalid;

    fn try_from(value: DeviceLaunchInput) -> Result<Self, Invalid> {
        Ok(pb::LaunchDeviceAppRequest {
            target: target(value.device, value.pane)?,
            bundle: value.bundle,
            arguments: value.arguments.unwrap_or_default(),
        })
    }
}

impl TryFrom<pb::LaunchDeviceAppRequest> for DeviceLaunchInput {
    type Error = Invalid;

    fn try_from(value: pb::LaunchDeviceAppRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceLaunchInput {
            device,
            pane,
            bundle: value.bundle,
            arguments: given(value.arguments),
        })
    }
}

impl TryFrom<DeviceTerminateInput> for pb::TerminateDeviceAppRequest {
    type Error = Invalid;

    fn try_from(value: DeviceTerminateInput) -> Result<Self, Invalid> {
        Ok(pb::TerminateDeviceAppRequest {
            target: target(value.device, value.pane)?,
            bundle: value.bundle,
        })
    }
}

impl TryFrom<pb::TerminateDeviceAppRequest> for DeviceTerminateInput {
    type Error = Invalid;

    fn try_from(value: pb::TerminateDeviceAppRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceTerminateInput {
            device,
            pane,
            bundle: value.bundle,
        })
    }
}

impl TryFrom<DeviceOpenUrlInput> for pb::OpenUrlOnDeviceRequest {
    type Error = Invalid;

    fn try_from(value: DeviceOpenUrlInput) -> Result<Self, Invalid> {
        Ok(pb::OpenUrlOnDeviceRequest {
            target: target(value.device, value.pane)?,
            url: value.url,
        })
    }
}

impl TryFrom<pb::OpenUrlOnDeviceRequest> for DeviceOpenUrlInput {
    type Error = Invalid;

    fn try_from(value: pb::OpenUrlOnDeviceRequest) -> Result<Self, Invalid> {
        let (device, pane) = target_fields(value.target);
        Ok(DeviceOpenUrlInput {
            device,
            pane,
            url: value.url,
        })
    }
}
