use block2::DynBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, ClassType, DefinedClass, class, define_class, ffi, msg_send, sel};
use objc2_foundation::{NSArray, NSError, NSString};

const NAMELESS: &str = "file";
const USER_CANCELLED: isize = 3072;

static STAND_IN: u8 = 0;

struct Promise {
    source: Weak<AnyObject>,
    name: Retained<NSString>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ArdiaFilePromiseStandIn"]
    #[ivars = Promise]
    struct StandIn;

    impl StandIn {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn name(&self, provider: &AnyObject, kind: &AnyObject) -> Retained<NSString> {
            let promise = self.ivars();
            promise
                .source
                .load()
                .and_then(|source| file_name(&source, provider, kind))
                .unwrap_or_else(|| promise.name.clone())
        }

        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write(
            &self,
            provider: &AnyObject,
            url: &AnyObject,
            done: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            if let Some(source) = self.ivars().source.load() {
                let _: () = unsafe {
                    msg_send![&*source, filePromiseProvider: provider, writePromiseToURL: url, completionHandler: done]
                };
                return;
            }
            let cancelled: Retained<NSError> = unsafe {
                msg_send![
                    class!(NSError),
                    errorWithDomain: &*NSString::from_str("NSCocoaErrorDomain"),
                    code: USER_CANCELLED,
                    userInfo: std::ptr::null::<AnyObject>()
                ]
            };
            done.call((Retained::as_ptr(&cancelled).cast_mut(),));
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn queue(&self, provider: &AnyObject) -> Retained<AnyObject> {
            let asked = sel!(operationQueueForFilePromiseProvider:);
            match self.ivars().source.load() {
                Some(source) if source.class().responds_to(asked) => unsafe {
                    msg_send![&*source, operationQueueForFilePromiseProvider: provider]
                },
                _ => unsafe { msg_send![class!(NSOperationQueue), mainQueue] },
            }
        }
    }
);

fn file_name(
    source: &AnyObject,
    provider: &AnyObject,
    kind: &AnyObject,
) -> Option<Retained<NSString>> {
    unsafe { msg_send![source, filePromiseProvider: provider, fileNameForType: kind] }
}

pub(super) fn outlive_their_source(items: *mut AnyObject) {
    let Some(items) = (unsafe { items.cast::<NSArray<AnyObject>>().as_ref() }) else {
        return;
    };
    for item in items.iter() {
        let writer: Option<Retained<AnyObject>> = unsafe { msg_send![&*item, item] };
        if let Some(writer) = writer {
            outlive_its_source(&writer);
        }
    }
}

fn outlive_its_source(provider: &AnyObject) {
    let promises: bool =
        unsafe { msg_send![provider, isKindOfClass: class!(NSFilePromiseProvider)] };
    if !promises {
        return;
    }
    let source: Option<Retained<AnyObject>> = unsafe { msg_send![provider, delegate] };
    let Some(source) = source.filter(|source| source.class() != StandIn::class()) else {
        return;
    };
    let kind: Retained<AnyObject> = unsafe { msg_send![provider, fileType] };
    let name = file_name(&source, provider, &kind).unwrap_or_else(|| NSString::from_str(NAMELESS));
    let stand_in = StandIn::alloc().set_ivars(Promise {
        source: Weak::from_retained(&source),
        name,
    });
    let stand_in: Retained<StandIn> = unsafe { msg_send![super(stand_in), init] };
    unsafe {
        ffi::objc_setAssociatedObject(
            std::ptr::from_ref(provider).cast_mut(),
            (&raw const STAND_IN).cast(),
            Retained::as_ptr(&stand_in).cast_mut().cast(),
            ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
        let _: () = msg_send![provider, setDelegate: &*stand_in];
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2::rc::{Allocated, autoreleasepool};

    use super::*;

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "ArdiaTestPromiseSource"]
        #[ivars = bool]
        struct Source;

        impl Source {
            #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
            fn name(&self, _provider: &AnyObject, _kind: &AnyObject) -> Option<Retained<NSString>> {
                self.ivars().then(|| NSString::from_str("photo.png"))
            }

            #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
            fn write(
                &self,
                _provider: &AnyObject,
                _url: &AnyObject,
                done: &DynBlock<dyn Fn(*mut NSError)>,
            ) {
                done.call((std::ptr::null_mut(),));
            }
        }
    );

    fn dragged(named: bool, closes: bool) -> (Option<Retained<Source>>, Retained<AnyObject>) {
        autoreleasepool(|_| {
            let source = Source::alloc().set_ivars(named);
            let source: Retained<Source> = unsafe { msg_send![super(source), init] };
            let provider: Allocated<AnyObject> =
                unsafe { msg_send![class!(NSFilePromiseProvider), alloc] };
            let provider: Retained<AnyObject> = unsafe {
                msg_send![
                    provider,
                    initWithFileType: &*NSString::from_str("public.png"),
                    delegate: &*source
                ]
            };
            let item: Allocated<AnyObject> = unsafe { msg_send![class!(NSDraggingItem), alloc] };
            let item: Retained<AnyObject> =
                unsafe { msg_send![item, initWithPasteboardWriter: &*provider] };
            let items = NSArray::from_retained_slice(&[item]);
            let items = Retained::as_ptr(&items).cast_mut().cast();
            outlive_their_source(items);
            outlive_their_source(items);
            ((!closes).then_some(source), provider)
        })
    }

    #[test]
    fn a_file_promise_still_answers_after_its_page_closes() {
        for (named, closes, name) in [
            (true, false, "photo.png"),
            (true, true, "photo.png"),
            (false, false, NAMELESS),
            (false, true, NAMELESS),
        ] {
            let (_source, provider) = dragged(named, closes);
            let delegate: Option<Retained<AnyObject>> = unsafe { msg_send![&*provider, delegate] };
            let delegate = delegate.expect("the promise has someone to ask");
            let kind = NSString::from_str("public.png");
            let said = file_name(&delegate, &provider, &kind).map(|said| said.to_string());
            assert_eq!(
                said.as_deref(),
                Some(name),
                "named {named}, closes {closes}"
            );

            let failed = Rc::new(RefCell::new(Vec::new()));
            let told = failed.clone();
            let done = RcBlock::new(move |error: *mut NSError| {
                told.borrow_mut().push(!error.is_null());
            });
            let _: () = unsafe {
                msg_send![&*delegate, filePromiseProvider: &*provider, writePromiseToURL: &*kind, completionHandler: &*done]
            };
            assert_eq!(*failed.borrow(), [closes], "the receiver is told once");
        }
    }
}
