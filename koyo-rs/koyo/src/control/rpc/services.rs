//! The eight services of `koyo.app.v1` on a connection, from the registry: every operation's
//! RPC a call of its own type (`Served::call`), sized as the app's messages are; the session's
//! and the follows' streams their own.

use futures::channel::mpsc::UnboundedSender;
use koyo_app_api::accounts::AccountPick;
use koyo_app_api::ops::app::AppStatus;
use koyo_app_api::ops::project::ProjectList;
use koyo_app_api::ops::settings::SettingsGet;
use koyo_app_api::ops::tab::TabList;
use koyo_app_api::rpc::{FollowAccounts, MAX_ANSWER, MAX_CALL};
use koyo_proto::app::v1 as pb;
use tonic::{Request, Response};
use tonic::service::Routes;

use super::super::Request as Asked;
use super::super::accounts::Picking;
use super::super::follows::Theme;
use super::follow::Stream;
use super::session::Session;
use super::{Answer, Reached, Served};

/// The services, each an operation's RPC a call of the operation's type, with what's their own.
macro_rules! served {
    ([$({ $($own:tt)* })+] $($field:ident $server:ident::{$service:ident, $make:ident} {
        $($variant:ident => $op:ty, $method:ident($request:ident, $response:ident),)+
    })+) => {
        /// The services a connection that reached the app as `reached` is served, handing what
        /// they're asked to `requests`.
        pub(crate) fn routes(reached: &Reached, requests: &UnboundedSender<Asked>) -> Routes {
            let served = Served::new(reached, requests);
            Routes::default()
                $(.add_service(
                    pb::$server::$make::new(served.clone())
                        .max_decoding_message_size(MAX_CALL)
                        .max_encoding_message_size(MAX_ANSWER),
                ))+
        }

        $(
            #[tonic::async_trait]
            impl pb::$server::$service for Served {
                $($own)*

                $(
                    async fn $method(&self, request: Request<pb::$request>) -> Answer<pb::$response> {
                        self.call::<$op>(request).await
                    }
                )+
            }
        )+
    };
}

koyo_app_api::with_operations!(served, [
    {
        type OpenSessionStream = Session;
        type FollowAppStatusStream = Stream<pb::FollowAppStatusResponse>;
        type FollowAccountsStream = Stream<pb::FollowAccountsResponse>;

        async fn open_session(&self, request: Request<pb::OpenSessionRequest>) -> Answer<Session> {
            self.open(request).await
        }

        async fn follow_app_status(
            &self,
            request: Request<pb::FollowAppStatusRequest>,
        ) -> Answer<Self::FollowAppStatusStream> {
            self.follow::<AppStatus>(request).await
        }

        async fn follow_accounts(
            &self,
            request: Request<pb::FollowAccountsRequest>,
        ) -> Answer<Self::FollowAccountsStream> {
            self.follow::<FollowAccounts>(request).await
        }

        async fn pick_account(
            &self,
            request: Request<pb::PickAccountRequest>,
        ) -> Answer<pb::PickAccountResponse> {
            let caller = self.session(&request)?;
            let pick = AccountPick::try_from(request.into_inner())?;
            self.ask_for(|reply| Asked::PickAccount(Box::new(Picking { caller, pick, reply })))
                .await?;
            Ok(Response::new(pb::PickAccountResponse {}))
        }
    }
    {
        type FollowProjectsStream = Stream<pb::FollowProjectsResponse>;

        async fn follow_projects(
            &self,
            request: Request<pb::FollowProjectsRequest>,
        ) -> Answer<Self::FollowProjectsStream> {
            self.follow::<ProjectList>(request).await
        }
    }
    {
        type FollowTabsStream = Stream<pb::FollowTabsResponse>;

        async fn follow_tabs(
            &self,
            request: Request<pb::FollowTabsRequest>,
        ) -> Answer<Self::FollowTabsStream> {
            self.follow::<TabList>(request).await
        }
    }
    {}
    {}
    {}
    {}
    {
        type FollowSettingsStream = Stream<pb::FollowSettingsResponse>;
        type FollowLookStream = Stream<pb::FollowLookResponse>;

        async fn follow_settings(
            &self,
            request: Request<pb::FollowSettingsRequest>,
        ) -> Answer<Self::FollowSettingsStream> {
            self.follow::<SettingsGet>(request).await
        }

        async fn follow_look(
            &self,
            request: Request<pb::FollowLookRequest>,
        ) -> Answer<Self::FollowLookStream> {
            self.follow::<Theme>(request).await
        }
    }
]);
