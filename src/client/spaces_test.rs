use super::*;

// Do not log frames: the public roster, photos and history may contain real data.
pub(super) async fn reply(ws: &mut Socket) -> Result<Reply> {
    loop {
        let frame = ws.next().await.ok_or_else(|| anyhow!("EOF"))??;
        match frame {
            Message::Text(text) => {
                return serde_json::from_str(&text).map_err(|_| anyhow!("Invalid SES reply"));
            }
            Message::Close(_) => return Err(anyhow!("Connection closed")),
            _ => {}
        }
    }
}

// A Spaces reply separates the old room's queued events from the new roster
// and history. No private data may arrive while still in the public room.
async fn from_public(
    ws: &mut Socket,
    marker: &str,
    owner: &str,
    denied: bool,
) -> Result<(i64, Vec<Space>)> {
    let mut notice = false;
    loop {
        match reply(ws).await? {
            Reply::Past(post) | Reply::Chat(post) => {
                ensure!(post.text != marker, "Private chat reached public space")
            }
            Reply::Photos(rows) => ensure!(
                !rows.iter().any(|(name, _)| name == owner),
                "Private photo reached public space"
            ),
            Reply::Notice(_) => notice = true,
            Reply::Spaces { active, items } => {
                ensure!(notice == denied, "Unexpected switch notice state");
                return Ok((active, items));
            }
            _ => {}
        }
    }
}

async fn member(name: &str, marker: &str, owner: &str) -> Result<Socket> {
    let (mut ws, _, _, _) = register_test(name).await?;
    ws.send(json(&Request::Spaces)).await?;
    let (active, items) = from_public(&mut ws, marker, owner, false).await?;
    ensure!(active == 1 && items.len() == 1 && items[0].id == 1);
    Ok(ws)
}

async fn private_history(
    ws: &mut Socket,
    owner: &str,
    guest: &str,
    marker: &str,
    photo: &str,
) -> Result<()> {
    let (mut history, mut roster, mut picture) = (false, false, false);
    while !(history && roster && picture) {
        match reply(ws).await? {
            Reply::Past(post) | Reply::Chat(post) => {
                ensure!(
                    post.name == owner && post.text == marker && !history,
                    "Unexpected private history"
                );
                history = true;
            }
            Reply::Users(users) => {
                ensure!(
                    users.len() == 2
                        && [owner, guest]
                            .iter()
                            .all(|n| users.iter().any(|u| u.name == *n)),
                    "Unexpected private roster"
                );
                roster = true;
            }
            Reply::Photos(rows) => {
                ensure!(
                    rows.iter()
                        .any(|(name, data)| name == owner && data == photo),
                    "Photo mismatch"
                );
                picture = true;
            }
            Reply::Notice(_) | Reply::Spaces { .. } => return Err(anyhow!("Private sync failed")),
            _ => {}
        }
    }
    Ok(())
}

async fn channel_list(ws: &mut Socket, forbidden: &str) -> Result<(i64, Vec<Channel>)> {
    loop {
        match reply(ws).await? {
            Reply::TextReady(id) => {
                if let Reply::Channels { active, items } = reply(ws).await? {
                    ensure!(active == id);
                    return Ok((id, items));
                }
                return Err(anyhow!("Missing channel list after acknowledgement"));
            }
            Reply::Past(post) | Reply::Chat(post) => {
                ensure!(
                    post.text != forbidden,
                    "Channel chat leaked before switching"
                )
            }
            _ => {}
        }
    }
}

async fn voice_roster(ws: &mut Socket, channel: i64) -> Result<Vec<User>> {
    let mut latest = None;
    loop {
        match reply(ws).await? {
            Reply::Users(users) => latest = Some(users),
            Reply::VoiceReady(id) => {
                ensure!(id == channel);
                return latest.ok_or_else(|| anyhow!("Missing voice roster"));
            }
            _ => {}
        }
    }
}

async fn channels_and_dm(
    a: &mut Socket,
    b: &mut Socket,
    owner: &str,
    guest: &str,
    prefix: &str,
) -> Result<()> {
    let name = format!("{prefix}T");
    let marker = format!("{prefix}-channel");
    a.send(json(&Request::CreateChannel {
        name: name.clone(),
        voice: false,
    }))
    .await?;
    let (id, items) = channel_list(a, &marker).await?;
    ensure!(
        id > 0
            && items
                .iter()
                .any(|x| x.id == id && x.name == name && !x.voice)
    );
    a.send(json(&Request::Chat(marker.clone()))).await?;
    ensure!(matches!(reply(a).await?,Reply::Chat(p) if p.name==owner && p.text==marker));
    b.send(json(&Request::OpenText(id))).await?;
    let (active, _) = channel_list(b, &marker).await?;
    ensure!(active == id);
    ensure!(matches!(reply(b).await?,Reply::Past(p) if p.name==owner && p.text==marker));

    let dm = format!("{prefix}-dm");
    a.send(json(&Request::Direct {
        to: guest.into(),
        text: dm.clone(),
    }))
    .await?;
    loop {
        match reply(b).await? {
            Reply::Direct { peer, post } => {
                ensure!(peer == owner && post.name == owner && post.text == dm);
                break;
            }
            Reply::Chat(_) => return Err(anyhow!("DM delivered as channel chat")),
            _ => {}
        }
    }
    b.send(json(&Request::Inbox)).await?;
    loop {
        if let Reply::Inbox(names) = reply(b).await? {
            ensure!(names.iter().any(|n| n == owner));
            break;
        }
    }
    b.send(json(&Request::OpenDm(owner.into()))).await?;
    loop {
        if let Reply::DmHistory { peer, items } = reply(b).await? {
            ensure!(
                peer == owner && items.len() == 1 && items[0].name == owner && items[0].text == dm
            );
            break;
        }
    }

    let voice_name = format!("{prefix}V");
    a.send(json(&Request::CreateChannel {
        name: voice_name.clone(),
        voice: true,
    }))
    .await?;
    let (active, items) = channel_list(a, &dm).await?;
    ensure!(active == id);
    let voice_id = items
        .iter()
        .find(|c| c.voice && c.name == voice_name)
        .ok_or_else(|| anyhow!("Missing voice channel"))?
        .id;
    ensure!(voice_id > 0);
    a.send(json(&Request::VoiceChannel(voice_id))).await?;
    voice_roster(a, voice_id).await?;
    b.send(json(&Request::VoiceChannel(0))).await?;
    let apart = voice_roster(b, 0).await?;
    ensure!(
        apart
            .iter()
            .any(|u| u.name == owner && !u.voice && u.voice_channel == voice_id)
    );
    b.send(json(&Request::VoiceChannel(voice_id))).await?;
    let together = voice_roster(b, voice_id).await?;
    ensure!(
        together.len() == 2
            && together
                .iter()
                .all(|u| u.voice && u.voice_channel == voice_id)
    );
    b.send(json(&Request::Voice(false))).await?;
    voice_roster(b, -1).await?;
    Ok(())
}

#[tokio::test]
#[ignore = "Registers three disposable accounts and creates one private SES space"]
async fn spaces_isolation() -> Result<()> {
    let prefix = test_prefix();
    let owner = format!("{prefix}A");
    let guest = format!("{prefix}B");
    let space_name = format!("{prefix}S");
    let marker = format!("{prefix}-private");
    let photo = "A".repeat(16384);
    timeout(Duration::from_secs(45), async {
        let mut a = member(&owner, &marker, &owner).await?;
        let mut b = member(&guest, &marker, &owner).await?;
        let mut c = member(&format!("{prefix}C"), &marker, &owner).await?;
        a.send(json(&Request::CreateSpace(space_name.clone()))).await?;
        let (id, spaces) = from_public(&mut a, &marker, &owner, false).await?;
        ensure!(id > 1);
        ensure!(spaces.iter().any(|s| s.id == id && s.name == space_name), "Created space not found");
        // Confirm private membership before sending any synthetic content.
        ensure!(matches!(reply(&mut a).await?, Reply::Channels {active:0, ..}));
        ensure!(matches!(reply(&mut a).await?, Reply::Role{space,role:Role::Owner} if space==id));
        match reply(&mut a).await? {
            Reply::Users(users) => ensure!(users.len() == 1 && users[0].name == owner),
            _ => return Err(anyhow!("New space is not empty")),
        }
        a.send(json(&Request::Chat(marker.clone()))).await?;
        a.send(json(&Request::Photo(photo.clone()))).await?;
        ensure!(matches!(reply(&mut a).await?, Reply::Chat(p) if p.name == owner && p.text == marker));
        ensure!(matches!(reply(&mut a).await?, Reply::Photos(rows) if rows.iter().any(|(name,data)| name == &owner && data == &photo)));

        a.send(json(&Request::AddMember(guest.clone()))).await?;
        loop {
            match reply(&mut b).await? {
                Reply::Membership(items) => {
                    ensure!(items.iter().any(|s| s.id == id && s.name == space_name));
                    break;
                }
                Reply::Spaces {..} => return Err(anyhow!("Adding a member changed their current space")),
                Reply::Past(post)|Reply::Chat(post) => ensure!(post.text != marker, "Private chat reached public space"),
                Reply::Photos(rows) => ensure!(!rows.iter().any(|(name,_)| name == &owner), "Private photo reached public space"),
                _ => {}
            }
        }
        b.send(json(&Request::SwitchSpace(id))).await?;
        let (active, _) = from_public(&mut b, &marker, &owner, false).await?;
        ensure!(active == id);
        private_history(&mut b, &owner, &guest, &marker, &photo).await?;

        c.send(json(&Request::SwitchSpace(id))).await?;
        let (active, items) = from_public(&mut c, &marker, &owner, true).await?;
        ensure!(active == 1 && items.iter().all(|s| s.id != id), "Non-member entered private space");

        b.send(json(&Request::SwitchSpace(1))).await?;
        ensure!(matches!(reply(&mut b).await?, Reply::Spaces {active:1,..}));
        b.send(json(&Request::SwitchSpace(id))).await?;
        let (active, _) = from_public(&mut b, &marker, &owner, false).await?;
        ensure!(active == id);
        private_history(&mut b, &owner, &guest, &marker, &photo).await?;
        channels_and_dm(&mut a, &mut b, &owner, &guest, &prefix).await?;
        a.close(None).await?;
        b.close(None).await?;
        c.close(None).await?;
        Ok::<(),anyhow::Error>(())
    }).await?
}
