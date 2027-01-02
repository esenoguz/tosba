use super::spaces_test::reply;
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().join(format!("tosba-{:032x}", rand::random::<u128>()));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
    fn input(&self) -> PathBuf {
        self.0.join("source.bin")
    }
    fn output(&self) -> PathBuf {
        self.0.join("saved.bin")
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.input());
        let _ = fs::remove_file(self.output());
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn explicit_save_never_overwrites_and_cleans_up_partial_files() -> Result<()> {
    let tmp = Temp::new()?;
    let dest = tmp.output();
    for bad in [
        r"..\outside",
        r"C:\data\..\file.bin",
        r"\\server\data\file",
        r"C:\dir\foo.txt:stream",
        r"C:\temp\nul.exe",
    ] {
        assert!(Transfer::download(bad.into(), 1, 10).is_err());
    }
    assert!(Transfer::download(dest.clone(), 1, FILE_LIMIT + 1).is_err());
    let (mut item, _) = Transfer::download(dest.clone(), 1, (FILE_CHUNK + 1) as u64)?;
    assert!(!item.accept(1, 0, Some(STANDARD.encode(vec![3; FILE_CHUNK])))?);
    assert!(!dest.exists());
    drop(item);
    assert_eq!(fs::read_dir(&tmp.0)?.count(), 0);
    let (mut item, _) = Transfer::download(dest.clone(), 1, 3)?;
    fs::write(&dest, b"original")?;
    assert!(item.accept(1, 0, Some(STANDARD.encode(b"new"))).is_err());
    drop(item);
    assert_eq!(fs::read(&dest)?, b"original");
    assert!(Transfer::download(dest, 1, 3).is_err());
    assert_eq!(fs::read_dir(&tmp.0)?.count(), 1);
    Ok(())
}

#[test]
fn transfer_rejects_invalid_id_offset_payload_and_parallel_operations() -> Result<()> {
    let tmp = Temp::new()?;
    let (ui, _) = mpsc::channel();
    let mut room = Room::new(0, Default::default(), ui, true);
    let start = || Action::Download {
        id: 1,
        size: 3,
        path: tmp.output(),
    };
    for (id, offset, data) in [
        (2, 0, "YWJj"),
        (1, 1, "YWJj"),
        (1, 0, "eA=="),
        (1, 0, "****"),
    ] {
        room.action(start())?;
        assert!(room.action(start()).is_err());
        room.reply(json(&Reply::Data {
            id,
            offset,
            data: data.into(),
        }))?;
        assert!(room.transfer.is_none() && !tmp.output().exists());
    }
    room.action(start())?;
    room.reply(json(&Reply::FileError("test".into())))?;
    assert!(room.transfer.is_none());
    assert_eq!(fs::read_dir(&tmp.0)?.count(), 0);
    fs::File::create_new(tmp.input())?.set_len(FILE_LIMIT + 1)?;
    assert!(Transfer::upload(tmp.input(), None, 1, 0).is_err());
    Ok(())
}

#[test]
fn read_only_downgrade_cancels_call_and_disallows_posts_not_dms() -> Result<()> {
    let (ui, _) = mpsc::channel();
    let mut room = Room::new(0, Default::default(), ui, true);
    room.action(Action::VoiceChannel(3))?;
    room.reply(json(&Reply::Role {
        space: 1,
        role: Role::ReadOnly,
    }))?;
    assert!(room.voice_pending.is_empty());
    assert!(room.action(Action::Voice(true)).is_err());
    assert!(room.action(Action::Send("channel".into())).is_err());
    room.action(Action::Direct {
        to: "other".into(),
        text: "dm".into(),
    })?;
    Ok(())
}

async fn until(ws: &mut Socket, check: impl Fn(&Reply) -> bool) -> Result<Reply> {
    timeout(Duration::from_secs(12), async {
        loop {
            let r = reply(ws).await?;
            if check(&r) {
                return Ok(r);
            }
            ensure!(!matches!(r, Reply::FileError(_)), "File operation rejected");
        }
    })
    .await?
}

async fn account(name: &str) -> Result<Socket> {
    let (mut ws, _, _, _) = register_test(name).await?;
    ws.send(json(&Request::Spaces)).await?;
    until(&mut ws, |r| matches!(r, Reply::Spaces { active: 1, .. })).await?;
    Ok(ws)
}

async fn monitored(
    ws: &mut Socket,
    others: [&mut Socket; 2],
    transfer: (Transfer, Request),
) -> Result<()> {
    let mut keepalive = tokio::time::interval(Duration::from_secs(7));
    let running = run_transfer(ws, transfer);
    tokio::pin!(running);
    let [a, b] = others;
    loop {
        tokio::select! {
        r=&mut running=>return r,
        _=keepalive.tick()=>{a.send(Message::Pong(Vec::new().into())).await?;b.send(Message::Pong(Vec::new().into())).await?;}
        }
    }
}
async fn run_transfer(ws: &mut Socket, (mut transfer, first): (Transfer, Request)) -> Result<()> {
    ws.send(json(&first)).await?;
    loop {
        let completed = match until(ws, |r| {
            matches!(r, Reply::Ready { .. } | Reply::Data { .. })
        })
        .await?
        {
            Reply::Ready { id, offset } => transfer.accept(id, offset, None)?,
            Reply::Data { id, offset, data } => transfer.accept(id, offset, Some(data))?,
            _ => unreachable!(),
        };
        if completed {
            return Ok(());
        }
        let request = loop {
            if let Some(part) = transfer.next()? {
                break part;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        };
        ws.send(json(&request)).await?;
    }
}

#[tokio::test]
#[ignore = "Three disposable accounts, private test space, 20 MiB streamed each way"]
async fn roles_and_large_file() -> Result<()> {
    let prefix = test_prefix();
    let owner = format!("{prefix}A");
    let guest = format!("{prefix}B");
    let room_name = format!("{prefix}S");
    timeout(Duration::from_secs(180),async {
        let mut a=account(&owner).await?;
        let mut b=account(&guest).await?;
        let mut c=account(&format!("{prefix}C")).await?;
        a.send(json(&Request::CreateSpace(room_name.clone()))).await?;
        let Reply::Spaces{active:space,..}=until(&mut a,|r|matches!(r,Reply::Spaces{active,items} if *active>1 && items.iter().any(|s|s.id==*active && s.name==room_name))).await? else {unreachable!()};
        until(&mut a,|r|matches!(r,Reply::Role{space:id,role:Role::Owner} if *id==space)).await?;
        a.send(json(&Request::AddMember(guest.clone()))).await?;
        until(&mut b,|r|matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space))).await?;
        b.send(json(&Request::SwitchSpace(space))).await?;
        until(&mut b,|r|matches!(r,Reply::Role{space:id,role:Role::Member} if *id==space)).await?;
        a.send(json(&Request::Admin)).await?;
        until(&mut a,|r|matches!(r,Reply::Admin{space:id,members} if *id==space && members.iter().any(|(name,role)|name==&guest && *role==Role::Member))).await?;
        let renamed=format!("{prefix}R");
        a.send(json(&Request::RenameSpace(renamed.clone()))).await?;
        until(&mut b,|r|matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space && s.name==renamed))).await?;
        b.send(json(&Request::VoiceChannel(0))).await?;
        until(&mut b,|r|matches!(r,Reply::VoiceReady(0))).await?;
        a.send(json(&Request::SetRole{name:guest.clone(),role:Role::ReadOnly})).await?;
        until(&mut b,|r|matches!(r,Reply::Role{space:id,role:Role::ReadOnly} if *id==space)).await?;
        until(&mut b,|r|matches!(r,Reply::VoiceReady(-1))).await?;
        b.send(json(&Request::Chat("blocked".into()))).await?;
        ensure!(matches!(until(&mut b,|r|matches!(r,Reply::Notice(_)|Reply::Chat(_))).await?,Reply::Notice(_)));
        a.send(json(&Request::SetRole{name:guest.clone(),role:Role::Member})).await?;
        until(&mut b,|r|matches!(r,Reply::Role{space:id,role:Role::Member} if *id==space)).await?;
        b.send(json(&Request::Chat(prefix.clone()))).await?;
        let Reply::Chat(own)=until(&mut b,|r|matches!(r,Reply::Chat(p) if p.name==guest && p.text==prefix)).await? else {unreachable!()};
        b.send(json(&Request::Delete(own.id))).await?;
        until(&mut a,|r|matches!(r,Reply::Deleted(id) if *id==own.id)).await?;

        let tmp=Temp::new()?;
        let mut source=fs::File::create_new(tmp.input())?;
        let block=vec![0x25;64*1024];
        for i in 0..FILE_LIMIT/block.len() as u64 {
            source.write_all(&i.to_le_bytes())?;
            source.write_all(&block[8..])?;
        }
        drop(source);
        monitored(&mut a,[&mut b,&mut c],Transfer::upload(tmp.input(),None,space,0)?).await?;
        let Reply::Chat(post)=until(&mut b,|r|matches!(r,Reply::Chat(p) if p.name==owner && p.file.is_some())).await? else {unreachable!()};
        ensure!(post.file.is_some_and(|f|f.name=="source.bin" && f.size==FILE_LIMIT));
        let id=post.id;
        c.send(json(&Request::Download{id,offset:0})).await?;
        ensure!(matches!(until(&mut c,|r|matches!(r,Reply::FileError(_)|Reply::Data{..})).await?,Reply::FileError(_)));
        monitored(&mut b,[&mut a,&mut c],Transfer::download(tmp.output(),id,FILE_LIMIT)?).await?;
        let mut saved=fs::File::open(tmp.output())?;
        ensure!(saved.metadata()?.len()==FILE_LIMIT);
        let mut actual=vec![0;block.len()];
        for i in 0..FILE_LIMIT/block.len() as u64 {
            saved.read_exact(&mut actual)?;
            ensure!(actual[..8]==i.to_le_bytes() && actual[8..]==block[8..],"Downloaded bytes do not match");
        }
        drop(saved);
        b.send(json(&Request::Delete(id))).await?;
        ensure!(matches!(until(&mut b,|r|matches!(r,Reply::Notice(_)|Reply::Deleted(_))).await?, Reply::Notice(_)));
        a.send(json(&Request::SetRole{name:guest.clone(),role:Role::Admin})).await?;
        until(&mut b,|r|matches!(r,Reply::Role{space:s,role:Role::Admin} if *s==space)).await?;
        b.send(json(&Request::Delete(id))).await?;
        until(&mut a,|r|matches!(r,Reply::Deleted(other) if *other==id)).await?;
        b.send(json(&Request::Download{id,offset:0})).await?;
        ensure!(matches!(until(&mut b,|r|matches!(r,Reply::FileError(_)|Reply::Data{..})).await?,Reply::FileError(_)));
        a.close(None).await?;
        b.close(None).await?;
        c.close(None).await?;
        Ok::<(),anyhow::Error>(())
    }).await?
}

#[test]
fn attachment_metadata_never_requests_a_download() -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut room = Room::new(0, Default::default(), tx, true);
    let post = Post {
        id: 71,
        name: "B".into(),
        text: String::new(),
        file: Some(Attachment {
            name: "ek.txt".into(),
            size: FILE_LIMIT,
        }),
    };
    room.reply(json(&Reply::Chat(post.clone())))?;
    room.in_dm = true;
    room.reply(json(&Reply::Direct {
        peer: "B".into(),
        post: post.clone(),
    }))?;
    room.reply(json(&Reply::DmHistory {
        peer: "B".into(),
        items: vec![post],
    }))?;
    assert!(matches!(rx.try_recv(), Ok(Event::Message(_))));
    assert!(matches!(rx.try_recv(), Ok(Event::Direct { .. })));
    assert!(matches!(rx.try_recv(), Ok(Event::DmHistory { .. })));
    assert!(room.pending.is_empty() && room.transfer.is_none());
    let tmp = Temp::new()?;
    room.action(Action::Download {
        id: 71,
        size: FILE_LIMIT,
        path: tmp.output(),
    })?;
    assert!(matches!(
        serde_json::from_str::<Request>(room.pending.last().unwrap().to_text()?)?,
        Request::Download { id: 71, offset: 0 }
    ));
    Ok(())
}

#[tokio::test]
#[ignore = "Three disposable accounts test a shared gesture and private text"]
async fn whisper_live_scope() -> Result<()> {
    let p = test_prefix();
    let names = [format!("{p}A"), format!("{p}B"), format!("{p}C")];
    let mut a = account(&names[0]).await?;
    let mut b = account(&names[1]).await?;
    let mut c = account(&names[2]).await?;
    a.send(json(&Request::CreateSpace(format!("{p}S")))).await?;
    let Reply::Spaces { active: space, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Spaces{active,..} if *active>1),
    )
    .await?
    else {
        unreachable!()
    };
    for (socket, name) in [(&mut b, &names[1]), (&mut c, &names[2])] {
        a.send(json(&Request::AddMember(name.clone()))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space)),
        )
        .await?;
        socket.send(json(&Request::SwitchSpace(space))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Role{space:id,..} if *id==space),
        )
        .await?;
    }
    for socket in [&mut a, &mut b, &mut c] {
        socket.send(json(&Request::SharedCrew)).await?;
        socket.send(json(&Request::Voice(true))).await?;
        until(socket, |r| matches!(r, Reply::VoiceReady(0))).await?;
    }
    a.send(json(&Request::Direct {
        to: names[1].clone(),
        text: p.clone(),
    }))
    .await?;
    let mut at = None;
    for (index, socket) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
        let Reply::Whisper {
            from,
            to,
            at: stamp,
        } = until(socket, |r| {
            matches!(
                r,
                Reply::Whisper { .. } | Reply::Direct { .. } | Reply::Chat(_)
            )
        })
        .await?
        else {
            anyhow::bail!("Unexpected message")
        };
        ensure!(from == names[0] && to == names[1] && *at.get_or_insert(stamp) == stamp);
        if index < 2 {
            ensure!(matches!(reply(socket).await?,Reply::Direct{post,..} if post.text==p));
        }
    }
    c.send(json(&Request::Inbox)).await?;
    ensure!(matches!(reply(&mut c).await?, Reply::Inbox(_)));
    Ok(())
}

#[tokio::test]
#[ignore = "Two disposable accounts on the configured server"]
async fn live_presence_and_png() -> Result<()> {
    let p = std::env::var("TOSBA_TEST_PREFIX")?;
    let an = format!("{p}a");
    let bn = format!("{p}b");
    let mut a = account(&an).await?;
    let mut b = account(&bn).await?;
    a.send(json(&Request::SetPresence(crate::wire::Presence::Gaming)))
        .await?;
    until(&mut b,|r|matches!(r,Reply::Users(us) if us.iter().any(|u|u.name==an && u.presence==crate::wire::Presence::Gaming))).await?;
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, 2, 2);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header()?.write_image_data(&[70; 12])?;
    }
    run_transfer(&mut a, Transfer::image(bytes.clone(), Some(bn), 1, 0)?).await?;
    let Reply::Direct { post, .. } =
        until(&mut b, |r| matches!(r,Reply::Direct{peer,..} if peer==&an)).await?
    else {
        unreachable!()
    };
    let file = post.file.unwrap();
    assert!(file.name.ends_with(".png"));
    let tmp = Temp::new()?;
    run_transfer(
        &mut b,
        Transfer::download(tmp.output(), post.id, file.size)?,
    )
    .await?;
    assert_eq!(fs::read(tmp.output())?, bytes);
    a.send(json(&Request::Delete(post.id))).await?;
    until(&mut b, |r| matches!(r,Reply::Deleted(id) if *id==post.id)).await?;
    Ok(())
}

#[tokio::test]
#[ignore = "Two disposable accounts and synthetic messages only. No OS input or screen capture."]
async fn live_control_relay() -> Result<()> {
    let p = std::env::var("TOSBA_CONTROL_TEST")?;
    let host = format!("{p}a");
    let guest = format!("{p}b");
    let mut a = account(&host).await?;
    let mut b = account(&guest).await?;
    a.send(json(&Request::CreateSpace(format!("{p}s")))).await?;
    let Reply::Spaces { active: space, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Spaces{active,..} if *active>1),
    )
    .await?
    else {
        unreachable!()
    };
    a.send(json(&Request::AddMember(guest.clone()))).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space)),
    )
    .await?;
    b.send(json(&Request::SwitchSpace(space))).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::Role{space:id,..} if *id==space),
    )
    .await?;
    for s in [&mut a, &mut b] {
        s.send(json(&Request::Voice(true))).await?;
        until(s, |r| matches!(r, Reply::VoiceReady(0))).await?;
    }
    a.send(json(&Request::Share(true))).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::Users(us) if us.iter().any(|u|u.sharing)),
    )
    .await?;
    b.send(json(&Request::Watch(true))).await?;
    for s in [&mut a, &mut b] {
        s.send(json(&Request::AssistanceReady)).await?;
    }
    let Reply::Users(us)=until(&mut a,|r|matches!(r,Reply::Users(us) if us.len()==2 && us.iter().all(|u|u.voice && u.assistance==Some(true)) && us.iter().any(|u|u.watching))).await? else{unreachable!()};
    let x = us.iter().find(|u| u.sharing).unwrap();
    let y = us.iter().find(|u| u.watching).unwrap();
    let signal = |u: &User, event| json(&Request::Control(u.id, u.session, 27, event));
    a.send(signal(y, Control::Offer)).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::Control(id,s,27,Control::Offer) if *id==x.id&&*s==x.session),
    )
    .await?;
    b.send(signal(x, Control::Accept)).await?;
    until(
        &mut a,
        |r| matches!(r,Reply::Control(id,s,27,Control::Accept) if *id==y.id&&*s==y.session),
    )
    .await?;
    let sample = Control::Input(vec![Gesture::Pointer {
        x: 32,
        y: 122,
        buttons: 0,
        wheel: 0,
    }]);
    b.send(signal(x, sample.clone())).await?;
    until(
        &mut a,
        |r| matches!(r,Reply::Control(_,_,27,e) if e==&sample),
    )
    .await?;
    b.send(json(&Request::Voice(false))).await?;
    until(&mut b, |r| matches!(r, Reply::VoiceReady(-1))).await?;
    b.send(signal(x, sample)).await?;
    b.send(json(&Request::SetPresence(Presence::Busy))).await?;
    let reply=until(&mut a,|r|matches!(r,Reply::Control(..))||matches!(r,Reply::Users(us) if us.iter().any(|u|u.name==guest && u.presence==Presence::Busy))).await?;
    ensure!(matches!(reply, Reply::Users(_)));
    Ok(())
}

#[tokio::test]
#[ignore = "Three disposable accounts in a private test space"]
async fn live_voice_permissions() -> Result<()> {
    let p = std::env::var("TOSBA_MOD_TEST")?;
    let owner = format!("{p}a");
    let guest = format!("{p}b");
    let third = format!("{p}c");
    let mut a = account(&owner).await?;
    let mut b = account(&guest).await?;
    let mut c = account(&third).await?;
    a.send(json(&Request::CreateSpace(format!("{p}s")))).await?;
    let Reply::Spaces { active: space, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Spaces{active,..} if *active>1),
    )
    .await?
    else {
        unreachable!()
    };
    for (socket, name) in [(&mut b, guest.clone()), (&mut c, third.clone())] {
        a.send(json(&Request::AddMember(name))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space)),
        )
        .await?;
        socket.send(json(&Request::SwitchSpace(space))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Role{space:id,role:Role::Member} if *id==space),
        )
        .await?;
    }
    // Keep a private call alive while the watcher browses public chat and DMs.
    for socket in [&mut a, &mut b] {
        socket.send(json(&Request::Voice(true))).await?;
        until(socket, |r| matches!(r, Reply::VoiceReady(0))).await?;
    }
    a.send(json(&Request::Share(true))).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::Users(u) if u.iter().any(|v|v.name==owner&&v.sharing)),
    )
    .await?;
    b.send(json(&Request::Watch(true))).await?;
    let Reply::Users(before) = until(
        &mut b,
        |r| matches!(r,Reply::Users(u) if u.iter().any(|v|v.name==guest&&v.watching)),
    )
    .await?
    else {
        unreachable!()
    };
    let watcher = before.iter().find(|v| v.name == guest).unwrap();
    let host = before.iter().find(|v| v.name == owner).unwrap();
    b.send(json(&Request::Browse(1))).await?;
    let Reply::Browsing {
        chat, media: call, ..
    } = until(
        &mut b,
        |r| matches!(r,Reply::Browsing{media_space,..} if *media_space==space),
    )
    .await?
    else {
        unreachable!()
    };
    ensure!(chat.iter().all(|v| !v.voice && !v.watching && !v.sharing));
    ensure!(
        call.iter()
            .any(|v| v.id == watcher.id && v.session == watcher.session && v.voice && v.watching)
    );
    b.send(json(&Request::Inbox)).await?;
    b.send(json(&Request::OpenDm(owner.clone()))).await?;
    until(
        &mut b,
        |r| matches!(r,Reply::DmHistory{peer,..} if peer==&owner),
    )
    .await?;
    b.send(json(&Request::Signal(
        host.id,
        host.session,
        "call-check".into(),
    )))
    .await?;
    until(&mut a,|r|matches!(r,Reply::Signal(i,t,m) if *i==watcher.id&&*t==watcher.session&&m=="call-check")).await?;
    test_media_packet(&mut a, &mut b, host.id, watcher.id, VOICE).await?;
    test_media_packet(&mut b, &mut a, watcher.id, host.id, VOICE).await?;
    test_media_packet(&mut a, &mut b, host.id, watcher.id, SCREEN).await?;
    b.send(json(&Request::Browse(space))).await?;
    until(&mut b,|r|matches!(r,Reply::Users(u) if u.iter().any(|v|v.id==watcher.id&&v.session==watcher.session&&v.watching&&v.voice))).await?;
    for socket in [&mut a, &mut b] {
        socket.send(json(&Request::Share(false))).await?;
        socket.send(json(&Request::Voice(false))).await?;
        until(socket, |r| matches!(r, Reply::VoiceReady(-1))).await?;
    }
    a.send(json(&Request::CreateChannel {
        name: "test".into(),
        voice: true,
    }))
    .await?;
    let Reply::Channels { items, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Channels{items,..} if items.iter().any(|c|c.voice)),
    )
    .await?
    else {
        unreachable!()
    };
    let to = items.iter().find(|c| c.voice).unwrap().id;
    c.send(json(&Request::VoiceChannel(0))).await?;
    until(&mut c, |r| matches!(r, Reply::VoiceReady(0))).await?;
    let Reply::Users(us) = until(
        &mut b,
        |r| matches!(r,Reply::Users(us) if us.iter().any(|u|u.name==third&&u.voice_channel==0)),
    )
    .await?
    else {
        unreachable!()
    };
    let t = us.iter().find(|u| u.name == third).unwrap();
    let op = |act| json(&Request::Moderate(t.id, t.session, act));
    use VoiceAdmin::*;
    b.send(op(Mute(true))).await?;
    until(&mut b, |r| matches!(r, Reply::Notice(_))).await?;
    for bit in [1, 4, 2] {
        a.send(json(&Request::SetVoiceRight(
            space,
            Role::Member,
            bit,
            true,
        )))
        .await?;
        until(&mut b,|r|matches!(r,Reply::Users(us) if us.iter().any(|u|u.voice_rights.mask(Role::Member)&bit!=0))).await?;
        if bit == 1 {
            b.send(op(Mute(true))).await?;
            until(&mut c,|r|matches!(r,Reply::Users(us) if us.iter().any(|u|u.id==t.id&&u.server_muted&&u.muted))).await?;
            c.send(json(&Request::Mute(false))).await?;
            until(&mut c,|r|matches!(r,Reply::Users(us) if us.iter().any(|u|u.id==t.id&&u.server_muted&&u.muted))).await?;
            b.send(op(Disconnect)).await?;
            until(&mut b, |r| matches!(r, Reply::Notice(_))).await?;
            b.send(op(Mute(false))).await?;
            until(&mut c,|r|matches!(r,Reply::Users(us) if us.iter().any(|u|u.id==t.id&&!u.server_muted&&!u.muted))).await?;
        }
    }
    b.send(op(Move(to))).await?;
    let Reply::Users(us) = until(
        &mut b,
        |r| matches!(r,Reply::Users(us) if us.iter().any(|u|u.id==t.id&&u.voice_channel==to)),
    )
    .await?
    else {
        unreachable!()
    };
    let next = us.iter().find(|u| u.id == t.id).unwrap();
    ensure!(next.session != t.session);
    b.send(op(Disconnect)).await?;
    until(&mut b, |r| matches!(r, Reply::Notice(_))).await?;
    b.send(json(&Request::Moderate(next.id, next.session, Disconnect)))
        .await?;
    until(
        &mut c,
        |r| matches!(r,Reply::Users(us) if us.iter().any(|u|u.id==t.id&&u.voice_channel<0)),
    )
    .await?;
    Ok(())
}
async fn test_media_packet(
    sender: &mut Socket,
    receiver: &mut Socket,
    from: u8,
    to: u8,
    kind: u8,
) -> Result<()> {
    sender
        .send(Message::binary(media(kind, 1u16 << to, 35, b"call-test")))
        .await?;
    timeout(Duration::from_secs(5), async {
        loop {
            if let Message::Binary(data) = receiver.next().await.ok_or_else(|| anyhow!("EOF"))?? {
                ensure!(unpack(&data) == Some((kind, from as u16, 35, &b"call-test"[..])));
                return Ok::<(), anyhow::Error>(());
            }
        }
    })
    .await?
}

#[tokio::test]
#[ignore = "Three disposable accounts in a private space"]
async fn theatre_live() -> Result<()> {
    let p = std::env::var("TOSBA_MOD_TEST")?;
    let mut a = account(&format!("{p}a")).await?;
    let mut b = account(&format!("{p}b")).await?;
    let mut c = account(&format!("{p}c")).await?;
    a.send(json(&Request::CreateSpace(format!("{p}s")))).await?;
    let Reply::Spaces { active: space, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Spaces{active,..} if *active>1),
    )
    .await?
    else {
        unreachable!()
    };
    for (socket, suffix) in [(&mut b, "b"), (&mut c, "c")] {
        a.send(json(&Request::AddMember(format!("{p}{suffix}"))))
            .await?;
        until(
            socket,
            |r| matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space)),
        )
        .await?;
        socket.send(json(&Request::SwitchSpace(space))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Role{space:id,..} if *id==space),
        )
        .await?;
    }
    for (i, socket) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
        socket.send(json(&Request::Theatre(i as u8))).await?;
        socket.send(json(&Request::Voice(true))).await?;
        until(socket, |r| matches!(r, Reply::VoiceReady(0))).await?;
    }
    tokio::time::sleep(Duration::from_millis(450)).await;
    a.send(json(&Request::Direct {
        to: format!("{p}b"),
        text: "never in the scene".into(),
    }))
    .await?;
    let mut baseline = None;
    for socket in [&mut a, &mut b, &mut c] {
        let Reply::Scene(s) = until(
            socket,
            |r| matches!(r,Reply::Scene(s) if (31..=40).contains(&s.id)),
        )
        .await?
        else {
            unreachable!()
        };
        ensure!(s.cast.len() == 3 && s.cast[2].1 == 2);
        let bytes = serde_json::to_string(&s)?;
        ensure!(!bytes.contains("never"));
        if let Some(first) = &baseline {
            ensure!(first == &bytes)
        } else {
            baseline = Some(bytes)
        }
    }
    Ok(())
}
#[tokio::test]
#[ignore = "Three disposable accounts in a private space"]
async fn rpg_live() -> Result<()> {
    let p = std::env::var("TOSBA_MOD_TEST")?;
    let mut a = account(&format!("{p}a")).await?;
    let mut b = account(&format!("{p}b")).await?;
    let mut c = account(&format!("{p}c")).await?;
    a.send(json(&Request::CreateSpace(format!("{p}s")))).await?;
    let Reply::Spaces { active: space, .. } = until(
        &mut a,
        |r| matches!(r,Reply::Spaces{active,..} if *active>1),
    )
    .await?
    else {
        unreachable!()
    };
    for (socket, suffix) in [(&mut b, "b"), (&mut c, "c")] {
        a.send(json(&Request::AddMember(format!("{p}{suffix}"))))
            .await?;
        until(
            socket,
            |r| matches!(r,Reply::Membership(items) if items.iter().any(|s|s.id==space)),
        )
        .await?;
        socket.send(json(&Request::SwitchSpace(space))).await?;
        until(
            socket,
            |r| matches!(r,Reply::Role{space:id,..} if *id==space),
        )
        .await?;
    }
    for (i, socket) in [&mut a, &mut b, &mut c].into_iter().enumerate() {
        use crate::game::Cmd;
        socket.send(json(&Request::Game(Cmd::Sync))).await?; socket.send(json(&Request::Game(Cmd::Look(i as u8+1)))).await?;
        socket
            .send(json(&Request::Game(Cmd::Class(i as u8))))
            .await?;
        until(
            socket,
            |r| matches!(r,Reply::Profile(v) if v.hero.enabled&&v.hero.class==i as u8),
        )
        .await?;
        socket.send(json(&Request::Game(Cmd::Desktop(true)))).await?;
        until(socket,|r|matches!(r,Reply::Battle(b) if b.solo&&b.party.len()==1&&b.max_hp==0)).await?;
        socket.send(json(&Request::Voice(true))).await?;
        until(socket, |r| matches!(r, Reply::VoiceReady(0))).await?;
    }
    let mut first = None;
    for s in [&mut a, &mut b, &mut c] {
        let Reply::Battle(b) =
            until(s, |r| matches!(r,Reply::Battle(b) if b.party.len()==3)).await?
        else {
            unreachable!()
        };
        assert!(b.party.iter().all(|f|f.look==f.class+1));assert_eq!(crate::game::MOBS[b.monster as usize].2,b.area);let bytes = serde_json::to_vec(&b)?;
        assert_eq!(first.get_or_insert(bytes.clone()), &bytes);
    }
    println!(
        "3 identical battle snapshots: {} bytes",
        first.unwrap().len()
    );
    Ok(())
}
