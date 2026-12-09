//! Native Windows Share sheet for the notch Shelf. No network transfer is performed
//! by WacOS: the user chooses the destination in the system UI.
use comum::windows::core::*;
use comum::windows::ApplicationModel::DataTransfer::*;
use comum::windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use comum::windows::Foundation::Collections::IIterable;
use comum::windows::Storage::{IStorageItem, StorageFile, StorageFolder};
use comum::windows::Win32::Foundation::HWND;
use comum::windows::Win32::System::WinRT::{RoGetActivationFactory, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use comum::windows::Win32::UI::Shell::IDataTransferManagerInterop;
use std::cell::RefCell;

thread_local! {
    static REGISTRATION: RefCell<Option<(DataTransferManager, EventRegistrationToken)>> = const { RefCell::new(None) };
}

fn fill(request: &DataRequest, paths: &[String]) -> Result<()> {
    let mut items: Vec<IStorageItem> = Vec::new();
    for path in paths {
        let p = HSTRING::from(path);
        if std::path::Path::new(path).is_dir() {
            if let Ok(folder) = StorageFolder::GetFolderFromPathAsync(&p).and_then(|op| op.get()) {
                items.push(folder.cast()?);
            }
        } else if let Ok(file) = StorageFile::GetFileFromPathAsync(&p).and_then(|op| op.get()) {
            items.push(file.cast()?);
        }
    }
    if items.is_empty() {
        return request.FailWithDisplayText(&HSTRING::from("No readable files to share."));
    }
    let data = request.Data()?;
    data.Properties()?.SetTitle(&HSTRING::from("WacOS Shelf"))?;
    let iterable = IIterable::<IStorageItem>::try_from(items.into_iter().map(Some).collect::<Vec<_>>())?;
    data.SetStorageItemsReadOnly(&iterable)?;
    Ok(())
}

pub fn show(hwnd: HWND, paths: Vec<String>) -> Result<()> {
    if paths.is_empty() { return Ok(()); }
    let interop: IDataTransferManagerInterop = unsafe { RoGetActivationFactory(&HSTRING::from("Windows.ApplicationModel.DataTransfer.DataTransferManager"))? };
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    REGISTRATION.with(|reg| {
        if let Some((old, token)) = reg.borrow_mut().take() {
            let _ = old.RemoveDataRequested(token);
        }
    });
    let token = manager.DataRequested(&TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
        let Some(args) = args else { return Ok(()); };
        let request = args.Request()?;
        let deferral = request.GetDeferral()?;
        let paths = paths.clone();
        std::thread::spawn(move || {
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok() };
            if !initialized || fill(&request, &paths).is_err() {
                let _ = request.FailWithDisplayText(&HSTRING::from("Could not prepare files for sharing."));
            }
            let _ = deferral.Complete();
            if initialized { unsafe { RoUninitialize(); } }
        });
        Ok(())
    }))?;
    REGISTRATION.with(|reg| *reg.borrow_mut() = Some((manager, token)));
    unsafe { interop.ShowShareUIForWindow(hwnd) }
}
