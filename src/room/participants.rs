use crate::ui::status_badge::StatusBadge;
use crate::utils::participant_label;
use livekit::{e2ee::EncryptionType, prelude::*, track::VideoQuality};

/// A change to a remote track subscription, requested from the participants list.
#[derive(Debug)]
pub enum TrackCmd {
    Subscribe(RemoteTrackPublication),
    Unsubscribe(RemoteTrackPublication),
    SetVideoQuality(RemoteTrackPublication, VideoQuality),
}

impl TrackCmd {
    /// Must run inside the Tokio runtime, hence the round trip through a
    /// service actor: `set_subscribed` calls `tokio::spawn` through the
    /// subscription callback, which panics on the egui thread.
    pub fn apply(self) {
        match self {
            TrackCmd::Subscribe(publication) => publication.set_subscribed(true),
            TrackCmd::Unsubscribe(publication) => publication.set_subscribed(false),
            TrackCmd::SetVideoQuality(publication, quality) => {
                publication.set_video_quality(quality)
            }
        }
    }
}

/// Where the participants list sends its [`TrackCmd`]s, so it works with any
/// service that owns a room.
pub trait TrackCommands {
    fn track_cmd(&self, cmd: TrackCmd);
}

/// Scrollable list of the local and remote participants and their track
/// publications.
pub struct ParticipantsPanel<'a> {
    pub room: Option<&'a Room>,
    pub commands: &'a dyn TrackCommands,
}

impl egui::Widget for ParticipantsPanel<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let ParticipantsPanel { room, commands } = self;
        ui.scope(|ui| {
            let Some(room) = room else {
                ui.label("Not connected");
                return;
            };

            egui::ScrollArea::vertical()
                .id_salt("participants_scroll")
                .show(ui, |ui| {
                    // Local participant first, so "you" are always visible and
                    // stable at the top.
                    ui.add(ParticipantCard {
                        commands,
                        participant: Participant::Local(room.local_participant()),
                    });

                    // Iterate with sorted keys to avoid flickers (immediate-mode UI).
                    let participants = room.remote_participants();
                    let mut sorted_participants = participants
                        .keys()
                        .cloned()
                        .collect::<Vec<ParticipantIdentity>>();
                    sorted_participants.sort_by(|a, b| a.as_str().cmp(b.as_str()));

                    for psid in sorted_participants {
                        let participant = participants.get(&psid).unwrap().clone();
                        ui.add(ParticipantCard {
                            commands,
                            participant: Participant::Remote(participant),
                        });
                    }
                });
        })
        .response
    }
}

/// One participant: a collapsible section titled by its name and identity, with a row per
/// track publication in the body.
struct ParticipantCard<'a> {
    commands: &'a dyn TrackCommands,
    participant: Participant,
}

impl egui::Widget for ParticipantCard<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let ParticipantCard {
            commands,
            participant,
        } = self;
        let is_local = matches!(participant, Participant::Local(_));
        let identity = participant.identity().0;
        let mut title = egui::Atoms::new(participant_label(&participant));
        if is_local {
            title.push_right(egui::RichText::new("(You)").weak());
        }
        egui::CollapsingHeader::new(title)
            .id_salt(("participant", is_local, identity.as_str()))
            .default_open(true)
            .show(ui, |ui| {
                ui.weak(format!(
                    "Client protocol: {}",
                    participant.client_protocol()
                ));
                let caps = participant.capabilities();
                let caps_str = if caps.is_empty() {
                    "(none)".to_string()
                } else {
                    caps.iter()
                        .map(|c| format!("{:?}", c))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                ui.weak(format!("Capabilities: {}", caps_str));

                // Sorted keys avoid flicker in immediate mode.
                let tracks = participant.track_publications();
                let mut sorted_tracks = tracks.keys().cloned().collect::<Vec<TrackSid>>();
                sorted_tracks.sort_by(|a, b| a.as_str().cmp(b.as_str()));

                for tsid in sorted_tracks {
                    let publication = tracks.get(&tsid).unwrap().clone();
                    ui.add(TrackPublicationRow {
                        commands,
                        publication,
                    });
                }
            })
            .header_response
    }
}

/// One track publication: encryption, name/source, simulcast, and muted status.
/// The quality menu and subscribe/unsubscribe controls apply only to remote
/// tracks, so they are hidden for the local participant's own publications.
struct TrackPublicationRow<'a> {
    commands: &'a dyn TrackCommands,
    publication: TrackPublication,
}

impl egui::Widget for TrackPublicationRow<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let TrackPublicationRow {
            commands,
            publication,
        } = self;
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.label("Encrypted - ");
                let enc_type = publication.encryption_type();
                let enc_label = format!("{:?}", enc_type);
                if enc_type == EncryptionType::None {
                    ui.add(StatusBadge::error(enc_label));
                } else {
                    ui.add(StatusBadge::ok(enc_label));
                }
            });

            ui.label(format!(
                "{} - {:?}",
                publication.name(),
                publication.source()
            ));

            ui.horizontal(|ui| {
                ui.label("Simulcasted - ");
                let is_simulcasted = publication.simulcasted();
                ui.label(if is_simulcasted { "Yes" } else { "No" });
                // The receiving-side quality selector only applies to a remote
                // subscription.
                if let TrackPublication::Remote(remote) = &publication
                    && is_simulcasted
                {
                    ui.menu_button("Set Quality", |ui| {
                        if ui.button("Low").clicked() {
                            commands.track_cmd(TrackCmd::SetVideoQuality(
                                remote.clone(),
                                VideoQuality::Low,
                            ));
                        } else if ui.button("Medium").clicked() {
                            commands.track_cmd(TrackCmd::SetVideoQuality(
                                remote.clone(),
                                VideoQuality::Medium,
                            ));
                        } else if ui.button("High").clicked() {
                            commands.track_cmd(TrackCmd::SetVideoQuality(
                                remote.clone(),
                                VideoQuality::High,
                            ));
                        }
                    });
                }
            });

            ui.horizontal(|ui| {
                if publication.is_muted() {
                    ui.add(StatusBadge::muted("Muted"));
                }

                // Subscription is a remote-only concept; you always "have" your
                // own local tracks.
                if let TrackPublication::Remote(remote) = &publication {
                    if remote.is_subscribed() {
                        ui.add(StatusBadge::ok("Subscribed"));
                    } else {
                        ui.add(StatusBadge::error("Unsubscribed"));
                    }

                    if remote.is_subscribed() {
                        if ui.button("Unsubscribe").clicked() {
                            commands.track_cmd(TrackCmd::Unsubscribe(remote.clone()));
                        }
                    } else if ui.button("Subscribe").clicked() {
                        commands.track_cmd(TrackCmd::Subscribe(remote.clone()));
                    }
                }
            });
        })
        .response
    }
}
