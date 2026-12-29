//! Definitions for [`Component`] reflection.
//! This allows inserting, updating, removing and generally interacting with components
//! whose types are only known at runtime.
//!
//! This module exports two types: [`ReflectComponentFns`] and [`ReflectComponent`].
//!
//! # Architecture
//!
//! [`ReflectComponent`] wraps a [`ReflectComponentFns`]. In fact, each method on
//! [`ReflectComponent`] wraps a call to a function pointer field in `ReflectComponentFns`.
//!
//! ## Who creates `ReflectComponent`s?
//!
//! When a user adds the `#[reflect(Component)]` attribute to their `#[derive(Reflect)]`
//! type, it tells the derive macro for `Reflect` to add the following single line to its
//! [`get_type_registration`] method (see the relevant code[^1]).
//!
//! ```
//! # use bevy_reflect::{CreateTypeData, Reflect};
//! # use bevy_ecs::prelude::{ReflectComponent, Component};
//! # #[derive(Default, Reflect, Component)]
//! # struct A;
//! # impl A {
//! #   fn foo() {
//! # let mut registration = bevy_reflect::TypeRegistration::of::<A>();
//! registration.insert::<ReflectComponent>(CreateTypeData::<Self>::create_type_data(()));
//! #   }
//! # }
//! ```
//!
//! This line adds a `ReflectComponent` to the registration data for the type in question.
//! The user can access the `ReflectComponent` for type `T` through the type registry,
//! as per the `trait_reflection.rs` example.
//!
//! The `CreateTypeData::<Self>::create_type_data(())` in the previous line calls the
//! `CreateTypeData<C>` implementation of `ReflectComponent`.
//!
//! The `CreateTypeData<C>` impl creates a function per field of [`ReflectComponentFns`].
//! In those functions, we call generic methods on [`World`] and [`EntityWorldMut`].
//!
//! The result is a `ReflectComponent` completely independent of `C`, yet capable
//! of using generic ECS methods such as `entity.get::<C>()` to get `&dyn Reflect`
//! with underlying type `C`, without the `C` appearing in the type signature.
//!
//! ## A note on code generation
//!
//! A downside of this approach is that monomorphized code (ie: concrete code
//! for generics) is generated **unconditionally**, regardless of whether it ends
//! up used or not.
//!
//! Adding `N` fields on `ReflectComponentFns` will generate `N × M` additional
//! functions, where `M` is how many types derive `#[reflect(Component)]`.
//!
//! Those functions will increase the size of the final app binary.
//!
//! [^1]: `crates/bevy_reflect/bevy_reflect_derive/src/registration.rs`
//!
//! [`get_type_registration`]: bevy_reflect::GetTypeRegistration::get_type_registration

use super::boxed_from_reflect_with_fallback;
use crate::{
    bundle::InsertMode,
    change_detection::{MaybeLocation, Mut, MutUntyped},
    component::{ComponentId, ComponentMutability},
    entity::{Entity, EntityMapper},
    prelude::Component,
    relationship::RelationshipHookMode,
    world::{
        unsafe_world_cell::UnsafeEntityCell, EntityMut, EntityWorldMut, FilteredEntityMut,
        FilteredEntityRef, World,
    },
};
use alloc::boxed::Box;
use bevy_platform::sync::Arc;
use bevy_ptr::{OwningPtr, Ptr, PtrMut};
use bevy_reflect::{CreateTypeData, FromReflect, PartialReflect, Reflect, TypePath, TypeRegistry};
use bevy_utils::prelude::DebugName;
use core::{any::TypeId, marker::PhantomData, mem::ManuallyDrop, ptr::NonNull};

/// A struct used to operate on reflected [`Component`] trait of a type.
///
/// A [`ReflectComponent`] for type `T` can be obtained via
/// [`bevy_reflect::TypeRegistration::data`].
#[derive(Clone)]
pub struct ReflectComponent(ReflectComponentKind);

/// Where a [`ReflectComponent`] finds what it does.
#[derive(Clone)]
enum ReflectComponentKind {
    /// The table of a type, handed to the functions every component shares.
    Type(&'static ComponentVTable),
    /// A custom implementation's own functions.
    Custom(Arc<ReflectComponentFns>),
}

/// The raw function pointers needed to make up a [`ReflectComponent`].
///
/// This is used when creating custom implementations of [`ReflectComponent`] with
/// [`ReflectComponent::new()`].
///
/// > **Note:**
/// > Creating custom implementations of [`ReflectComponent`] is an advanced feature that most users
/// > will not need.
/// > Usually a [`ReflectComponent`] is created for a type by deriving [`Reflect`]
/// > and adding the `#[reflect(Component)]` attribute.
/// > After adding the component to the [`TypeRegistry`],
/// > its [`ReflectComponent`] can then be retrieved when needed.
///
/// Creating a custom [`ReflectComponent`] may be useful if you need to create new component types
/// at runtime, for example, for scripting implementations.
///
/// By creating a custom [`ReflectComponent`] and inserting it into a type's
/// [`TypeRegistration`][bevy_reflect::TypeRegistration],
/// you can modify the way that reflected components of that type will be inserted into the Bevy
/// world.
#[derive(Clone)]
pub struct ReflectComponentFns {
    /// Function pointer implementing [`ReflectComponent::insert()`].
    pub insert: fn(&mut EntityWorldMut, &dyn PartialReflect, &TypeRegistry),
    /// Function pointer implementing [`ReflectComponent::apply()`].
    pub apply: fn(EntityMut, &dyn PartialReflect),
    /// Function pointer implementing [`ReflectComponent::apply_or_insert_mapped()`].
    pub apply_or_insert_mapped: fn(
        &mut EntityWorldMut,
        &dyn PartialReflect,
        &TypeRegistry,
        &mut dyn EntityMapper,
        RelationshipHookMode,
    ),
    /// Function pointer implementing [`ReflectComponent::remove()`].
    pub remove: fn(&mut EntityWorldMut),
    /// Function pointer implementing [`ReflectComponent::take()`].
    pub take: fn(&mut EntityWorldMut) -> Option<Box<dyn Reflect>>,
    /// Function pointer implementing [`ReflectComponent::contains()`].
    pub contains: fn(FilteredEntityRef) -> bool,
    /// Function pointer implementing [`ReflectComponent::reflect()`].
    pub reflect: for<'w> fn(FilteredEntityRef<'w, '_>) -> Option<&'w dyn Reflect>,
    /// Function pointer implementing [`ReflectComponent::reflect_mut()`].
    pub reflect_mut: for<'w> fn(FilteredEntityMut<'w, '_>) -> Option<Mut<'w, dyn Reflect>>,
    /// Function pointer implementing [`ReflectComponent::map_entities()`].
    pub map_entities: fn(&mut dyn Reflect, &mut dyn EntityMapper),
    /// Function pointer implementing [`ReflectComponent::reflect_unchecked_mut()`].
    ///
    /// # Safety
    /// The function may only be called with an [`UnsafeEntityCell`] that can be used to mutably access the relevant component on the given entity.
    pub reflect_unchecked_mut: unsafe fn(UnsafeEntityCell<'_>) -> Option<Mut<'_, dyn Reflect>>,
    /// Function pointer implementing [`ReflectComponent::copy()`].
    pub copy: fn(&World, &mut World, Entity, Entity, &TypeRegistry),
    /// Function pointer implementing [`ReflectComponent::register_component()`].
    pub register_component: fn(&mut World) -> ComponentId,
}

impl ReflectComponentFns {
    /// Get the default set of [`ReflectComponentFns`] for a specific component type.
    ///
    /// This is useful if you want to start with the default implementation before overriding some
    /// of the functions to create a custom implementation.
    pub fn new<T: Component + FromReflect + TypePath>() -> Self {
        // each a shim handing the type's table to the one function doing the work
        Self {
            insert: |entity, reflected, registry| {
                shared::insert(entity, reflected, registry, &VTableOf::<T>::VTABLE);
            },
            apply: |entity, reflected| shared::apply(entity, reflected, &VTableOf::<T>::VTABLE),
            apply_or_insert_mapped: |entity, reflected, registry, mapper, mode| {
                shared::apply_or_insert_mapped(
                    entity,
                    reflected,
                    registry,
                    mapper,
                    mode,
                    &VTableOf::<T>::VTABLE,
                );
            },
            remove: |entity| shared::remove(entity, &VTableOf::<T>::VTABLE),
            take: |entity| shared::take(entity, &VTableOf::<T>::VTABLE),
            contains: |entity| shared::contains(entity, &VTableOf::<T>::VTABLE),
            copy: |source_world, destination_world, source, destination, registry| {
                shared::copy(
                    source_world,
                    destination_world,
                    source,
                    destination,
                    registry,
                    &VTableOf::<T>::VTABLE,
                );
            },
            reflect: |entity| shared::reflect(entity, &VTableOf::<T>::VTABLE),
            reflect_mut: |entity| shared::reflect_mut(entity, &VTableOf::<T>::VTABLE),
            // SAFETY: the caller's
            reflect_unchecked_mut: |entity| unsafe {
                shared::reflect_unchecked_mut(entity, &VTableOf::<T>::VTABLE)
            },
            register_component: VTableOf::<T>::VTABLE.register,
            map_entities: VTableOf::<T>::VTABLE.map_entities,
        }
    }
}

impl ReflectComponent {
    /// Insert a reflected [`Component`] into the entity like [`insert()`](EntityWorldMut::insert).
    pub fn insert(
        &self,
        entity: &mut EntityWorldMut,
        component: &dyn PartialReflect,
        registry: &TypeRegistry,
    ) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => {
                shared::insert(entity, component, registry, vtable)
            }
            ReflectComponentKind::Custom(fns) => (fns.insert)(entity, component, registry),
        };
    }

    /// Uses reflection to set the value of this [`Component`] type in the entity to the given value.
    ///
    /// # Panics
    ///
    /// Panics if there is no [`Component`] of the given type.
    ///
    /// Will also panic if [`Component`] is immutable.
    pub fn apply<'a>(&self, entity: impl Into<EntityMut<'a>>, component: &dyn PartialReflect) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::apply(entity.into(), component, vtable),
            ReflectComponentKind::Custom(fns) => (fns.apply)(entity.into(), component),
        };
    }

    /// Uses reflection to set the value of this [`Component`] type in the entity to the given value or insert a new one if it does not exist.
    ///
    /// # Panics
    ///
    /// Panics if [`Component`] is immutable.
    pub fn apply_or_insert_mapped(
        &self,
        entity: &mut EntityWorldMut,
        component: &dyn PartialReflect,
        registry: &TypeRegistry,
        map: &mut dyn EntityMapper,
        relationship_hook_mode: RelationshipHookMode,
    ) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::apply_or_insert_mapped(
                entity,
                component,
                registry,
                map,
                relationship_hook_mode,
                vtable,
            ),
            ReflectComponentKind::Custom(fns) => (fns.apply_or_insert_mapped)(
                entity,
                component,
                registry,
                map,
                relationship_hook_mode,
            ),
        };
    }

    /// Removes this [`Component`] type from the entity. Does nothing if it doesn't exist.
    pub fn remove(&self, entity: &mut EntityWorldMut) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::remove(entity, vtable),
            ReflectComponentKind::Custom(fns) => (fns.remove)(entity),
        };
    }

    /// Removes this [`Component`] from the entity and returns its previous value.
    pub fn take(&self, entity: &mut EntityWorldMut) -> Option<Box<dyn Reflect>> {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::take(entity, vtable),
            ReflectComponentKind::Custom(fns) => (fns.take)(entity),
        }
    }

    /// Returns whether entity contains this [`Component`]
    pub fn contains<'w, 's>(&self, entity: impl Into<FilteredEntityRef<'w, 's>>) -> bool {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::contains(entity.into(), vtable),
            ReflectComponentKind::Custom(fns) => (fns.contains)(entity.into()),
        }
    }

    /// Gets the value of this [`Component`] type from the entity as a reflected reference.
    pub fn reflect<'w, 's>(
        &self,
        entity: impl Into<FilteredEntityRef<'w, 's>>,
    ) -> Option<&'w dyn Reflect> {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::reflect(entity.into(), vtable),
            ReflectComponentKind::Custom(fns) => (fns.reflect)(entity.into()),
        }
    }

    /// Gets the value of this [`Component`] type from the entity as a mutable reflected reference.
    ///
    /// # Panics
    ///
    /// Panics if [`Component`] is immutable.
    pub fn reflect_mut<'w, 's>(
        &self,
        entity: impl Into<FilteredEntityMut<'w, 's>>,
    ) -> Option<Mut<'w, dyn Reflect>> {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::reflect_mut(entity.into(), vtable),
            ReflectComponentKind::Custom(fns) => (fns.reflect_mut)(entity.into()),
        }
    }

    /// # Safety
    /// This method does not prevent you from having two mutable pointers to the same data,
    /// violating Rust's aliasing rules. To avoid this:
    /// * Only call this method with a [`UnsafeEntityCell`] that may be used to mutably access the component on the entity `entity`
    /// * Don't call this method more than once in the same scope for a given [`Component`].
    ///
    /// # Panics
    ///
    /// Panics if [`Component`] is immutable.
    pub unsafe fn reflect_unchecked_mut<'a>(
        &self,
        entity: UnsafeEntityCell<'a>,
    ) -> Option<Mut<'a, dyn Reflect>> {
        // SAFETY: safety requirements deferred to caller
        unsafe {
            match &self.0 {
                ReflectComponentKind::Type(vtable) => shared::reflect_unchecked_mut(entity, vtable),
                ReflectComponentKind::Custom(fns) => (fns.reflect_unchecked_mut)(entity),
            }
        }
    }

    /// Gets the value of this [`Component`] type from entity from `source_world` and [applies](Self::apply()) it to the value of this [`Component`] type in entity in `destination_world`.
    ///
    /// # Panics
    ///
    /// Panics if there is no [`Component`] of the given type or either entity does not exist.
    pub fn copy(
        &self,
        source_world: &World,
        destination_world: &mut World,
        source_entity: Entity,
        destination_entity: Entity,
        registry: &TypeRegistry,
    ) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => shared::copy(
                source_world,
                destination_world,
                source_entity,
                destination_entity,
                registry,
                vtable,
            ),
            ReflectComponentKind::Custom(fns) => (fns.copy)(
                source_world,
                destination_world,
                source_entity,
                destination_entity,
                registry,
            ),
        };
    }

    /// Register the type of this [`Component`] in [`World`], returning its [`ComponentId`].
    pub fn register_component(&self, world: &mut World) -> ComponentId {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => (vtable.register)(world),
            ReflectComponentKind::Custom(fns) => (fns.register_component)(world),
        }
    }

    /// Create a custom implementation of [`ReflectComponent`].
    ///
    /// This is an advanced feature,
    /// useful for scripting implementations,
    /// that should not be used by most users
    /// unless you know what you are doing.
    ///
    /// Usually you should derive [`Reflect`] and add the `#[reflect(Component)]` component
    /// to generate a [`ReflectComponent`] implementation automatically.
    ///
    /// See [`ReflectComponentFns`] for more information.
    pub fn new(fns: ReflectComponentFns) -> Self {
        Self(ReflectComponentKind::Custom(Arc::new(fns)))
    }

    /// The underlying function pointers implementing methods on `ReflectComponent`.
    ///
    /// This is useful when you want to keep track locally of an individual
    /// function pointer.
    ///
    /// Calling [`TypeRegistry::get`] followed by
    /// [`TypeRegistration::data::<ReflectComponent>`] can be costly if done several
    /// times per frame. Consider cloning [`ReflectComponent`] and keeping it
    /// between frames, cloning a `ReflectComponent` is very cheap.
    ///
    /// If you only need a subset of the methods on `ReflectComponent`,
    /// use `fn_pointers` to get the underlying [`ReflectComponentFns`]
    /// and copy the subset of function pointers you care about.
    ///
    /// [`TypeRegistration::data::<ReflectComponent>`]: bevy_reflect::TypeRegistration::data
    /// [`TypeRegistry::get`]: bevy_reflect::TypeRegistry::get
    ///
    /// `None` for a [`ReflectComponent`] made from its type, which has none of
    /// its own: [`ReflectComponentFns::new`] makes them.
    pub fn fn_pointers(&self) -> Option<&ReflectComponentFns> {
        match &self.0 {
            ReflectComponentKind::Type(_) => None,
            ReflectComponentKind::Custom(fns) => Some(fns),
        }
    }

    /// Calls a dynamic version of [`Component::map_entities`].
    pub fn map_entities(&self, component: &mut dyn Reflect, func: &mut dyn EntityMapper) {
        match &self.0 {
            ReflectComponentKind::Type(vtable) => (vtable.map_entities)(component, func),
            ReflectComponentKind::Custom(fns) => (fns.map_entities)(component, func),
        };
    }
}

/// What reflecting a component needs of its type, the rest of each function in
/// [`ReflectComponentFns`] being the same work for every one, done once by
/// [`ComponentId`] in [`shared`].
struct ComponentVTable {
    type_id: TypeId,
    name: fn() -> DebugName,
    mutable: bool,
    register: fn(&mut World) -> ComponentId,
    map_entities: fn(&mut dyn Reflect, &mut dyn EntityMapper),
    /// # Safety
    /// The pointer must be to a value of the type.
    as_reflect: unsafe fn(Ptr<'_>) -> &dyn Reflect,
    /// # Safety
    /// The pointer must be to a value of the type.
    as_reflect_mut: unsafe fn(PtrMut<'_>) -> &mut dyn Reflect,
    /// # Safety
    /// The pointer must be to a value of the type, which is moved out of it.
    into_box: unsafe fn(OwningPtr<'_>) -> Box<dyn Reflect>,
}

/// The one [`ComponentVTable`] of a component type.
struct VTableOf<C>(PhantomData<C>);

impl<C: Component + Reflect + TypePath> VTableOf<C> {
    const VTABLE: ComponentVTable = ComponentVTable {
        type_id: TypeId::of::<C>(),
        name: DebugName::type_name::<C>,
        mutable: C::Mutability::MUTABLE,
        register: |world| world.register_component::<C>(),
        map_entities: |component, mut mapper| {
            C::map_entities(component.downcast_mut::<C>().unwrap(), &mut mapper);
        },
        // SAFETY: the caller's
        as_reflect: |ptr| unsafe { ptr.deref::<C>() },
        // SAFETY: the caller's
        as_reflect_mut: |ptr| unsafe { ptr.deref_mut::<C>() },
        // SAFETY: the caller's
        into_box: |ptr| Box::new(unsafe { ptr.read::<C>() }),
    };
}

/// The work of each function in [`ReflectComponentFns`], compiled once for every
/// component.
mod shared {
    use super::*;

    impl ComponentVTable {
        /// The type's id in `world`, registering it if nothing has.
        fn id(&self, world: &mut World) -> ComponentId {
            match world.components().get_valid_id(self.type_id) {
                Some(id) => id,
                None => (self.register)(world),
            }
        }

        fn assert_mutable(&self, method: &str) {
            if !self.mutable {
                let name = (self.name)();
                let name = name.shortname();
                panic!("Cannot call `ReflectComponent::{method}` on component {name}. It is immutable, and cannot modified through reflection");
            }
        }

        /// A value of the type made from `reflected`.
        fn make(
            &self,
            reflected: &dyn PartialReflect,
            world: &mut World,
            registry: &TypeRegistry,
        ) -> Box<dyn Reflect> {
            boxed_from_reflect_with_fallback(
                reflected,
                world,
                registry,
                self.type_id,
                (self.name)(),
            )
        }

        /// Move `value` into `entity`.
        fn insert_box(
            &self,
            entity: &mut EntityWorldMut,
            value: Box<dyn Reflect>,
            mode: RelationshipHookMode,
        ) {
            // the write below is of the type the id was registered with
            assert_eq!(value.as_any().type_id(), self.type_id);
            let id = entity.world_scope(|world| self.id(world));
            // the box's memory outlives the value moved out of it, and is freed
            // without dropping that value, on an unwind too
            let mut value: Box<ManuallyDrop<dyn Reflect>> = {
                let raw = Box::into_raw(value) as *mut ManuallyDrop<dyn Reflect>;
                // SAFETY: `ManuallyDrop` is transparent, so the layout and the
                // metadata are those the box was made with
                unsafe { Box::from_raw(raw) }
            };
            let ptr = NonNull::from(&mut **value).cast::<u8>();
            // SAFETY: the value is of the type `id` names in this world, checked
            // above, aligned as its box was, and never read from its box again
            unsafe {
                entity.insert_by_id_with_caller(
                    id,
                    OwningPtr::new(ptr),
                    InsertMode::Replace,
                    MaybeLocation::caller(),
                    mode,
                );
            }
        }

        fn get_mut<'a>(&self, entity: &'a mut EntityMut) -> Option<Mut<'a, dyn Reflect>> {
            // SAFETY: a type id is registered with its own type alone
            self.get_mut_untyped(entity)
                .map(|value| value.map_unchanged(|ptr| unsafe { (self.as_reflect_mut)(ptr) }))
        }

        fn get_mut_untyped<'a>(&self, entity: &'a mut EntityMut) -> Option<MutUntyped<'a>> {
            let id = entity.component_id_of(self.type_id)?;
            entity.get_mut_by_id(id).ok()
        }
    }

    pub(super) fn insert(
        entity: &mut EntityWorldMut,
        reflected: &dyn PartialReflect,
        registry: &TypeRegistry,
        vtable: &ComponentVTable,
    ) {
        let value = entity.world_scope(|world| vtable.make(reflected, world, registry));
        vtable.insert_box(entity, value, RelationshipHookMode::Run);
    }

    pub(super) fn apply(
        mut entity: EntityMut,
        reflected: &dyn PartialReflect,
        vtable: &ComponentVTable,
    ) {
        vtable.assert_mutable("apply");
        vtable.get_mut(&mut entity).unwrap().apply(reflected);
    }

    pub(super) fn apply_or_insert_mapped(
        entity: &mut EntityWorldMut,
        reflected: &dyn PartialReflect,
        registry: &TypeRegistry,
        mapper: &mut dyn EntityMapper,
        mode: RelationshipHookMode,
        vtable: &ComponentVTable,
    ) {
        if vtable.mutable {
            if let Some(mut component) = vtable.get_mut(&mut entity.as_mutable()) {
                component.apply(reflected);
                (vtable.map_entities)(&mut *component, mapper);
                return;
            }
        }
        let mut value = entity.world_scope(|world| vtable.make(reflected, world, registry));
        (vtable.map_entities)(&mut *value, mapper);
        vtable.insert_box(entity, value, mode);
    }

    pub(super) fn remove(entity: &mut EntityWorldMut, vtable: &ComponentVTable) {
        // a type never registered is on no entity
        if let Some(id) = entity.world().components().get_valid_id(vtable.type_id) {
            entity.remove_by_id(id);
        }
    }

    pub(super) fn take(
        entity: &mut EntityWorldMut,
        vtable: &ComponentVTable,
    ) -> Option<Box<dyn Reflect>> {
        let id = entity.world().components().get_valid_id(vtable.type_id)?;
        // SAFETY: a type id is registered with its own type alone
        unsafe { entity.take_by_id_with(id, vtable.into_box) }
    }

    pub(super) fn contains(entity: FilteredEntityRef, vtable: &ComponentVTable) -> bool {
        entity.contains_type_id(vtable.type_id)
    }

    pub(super) fn reflect<'w>(
        entity: FilteredEntityRef<'w, '_>,
        vtable: &ComponentVTable,
    ) -> Option<&'w dyn Reflect> {
        let id = entity.component_id_of(vtable.type_id)?;
        // SAFETY: a type id is registered with its own type alone
        entity
            .get_by_id(id)
            .map(|ptr| unsafe { (vtable.as_reflect)(ptr) })
    }

    pub(super) fn reflect_mut<'w>(
        entity: FilteredEntityMut<'w, '_>,
        vtable: &ComponentVTable,
    ) -> Option<Mut<'w, dyn Reflect>> {
        vtable.assert_mutable("reflect_mut");
        let id = entity.component_id_of(vtable.type_id)?;
        // SAFETY: a type id is registered with its own type alone
        entity
            .into_mut_by_id(id)
            .map(|value| value.map_unchanged(|ptr| unsafe { (vtable.as_reflect_mut)(ptr) }))
    }

    /// # Safety
    /// `entity` must have access to write the component, with no other
    /// reference to it.
    pub(super) unsafe fn reflect_unchecked_mut<'w>(
        entity: UnsafeEntityCell<'w>,
        vtable: &ComponentVTable,
    ) -> Option<Mut<'w, dyn Reflect>> {
        vtable.assert_mutable("reflect_unchecked_mut");
        let id = entity.world().components().get_valid_id(vtable.type_id)?;
        // SAFETY: the access is the caller's, and a type id is registered with
        // its own type alone
        unsafe { entity.get_mut_by_id(id) }
            .ok()
            .map(|value| value.map_unchanged(|ptr| unsafe { (vtable.as_reflect_mut)(ptr) }))
    }

    pub(super) fn copy(
        source_world: &World,
        destination_world: &mut World,
        source_entity: Entity,
        destination_entity: Entity,
        registry: &TypeRegistry,
        vtable: &ComponentVTable,
    ) {
        let source = source_world
            .components()
            .get_valid_id(vtable.type_id)
            .and_then(|id| source_world.get_by_id(source_entity, id))
            // SAFETY: a type id is registered with its own type alone
            .map(|ptr| unsafe { (vtable.as_reflect)(ptr) })
            .unwrap();
        let value = vtable.make(source.as_partial_reflect(), destination_world, registry);
        vtable.insert_box(
            &mut destination_world.entity_mut(destination_entity),
            value,
            RelationshipHookMode::Run,
        );
    }
}

impl<C: Component + Reflect + TypePath> CreateTypeData<C> for ReflectComponent {
    fn create_type_data(_input: ()) -> Self {
        ReflectComponent(ReflectComponentKind::Type(&VTableOf::<C>::VTABLE))
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        entity::EntityHashMap,
        prelude::*,
        reflect::{ReflectComponent, ReflectComponentFns},
        relationship::RelationshipHookMode,
    };
    use alloc::{
        string::{String, ToString},
        sync::Arc,
        vec::Vec,
    };
    use bevy_reflect::{prelude::*, GetTypeRegistration, TypeRegistry};

    #[derive(Component, Reflect, Default, Clone, PartialEq, Debug)]
    #[reflect(Component, Default)]
    #[require(Needed)]
    struct Table {
        text: String,
        count: u32,
    }

    #[derive(Component, Reflect, Default, PartialEq, Debug)]
    #[reflect(Component, Default)]
    struct Needed(u8);

    #[derive(Component, Reflect, Default, PartialEq, Debug)]
    #[component(storage = "SparseSet")]
    #[reflect(Component, Default)]
    struct Sparse(String);

    #[derive(Component, Reflect, Default, PartialEq, Debug)]
    #[component(immutable)]
    #[reflect(Component, Default)]
    struct Fixed(u32);

    /// Counts its owners, so a value dropped twice or never shows.
    #[derive(Component, Reflect, Default, Clone)]
    #[reflect(Component, Default)]
    struct Counted(Arc<()>);

    /// Aligned past any allocation's least.
    #[derive(Component, Reflect, Default, PartialEq, Debug)]
    #[repr(align(64))]
    #[reflect(Component, Default)]
    struct Aligned(u8);

    #[derive(Component, Reflect, PartialEq, Debug)]
    #[relationship(relationship_target = Parts)]
    #[reflect(Component)]
    struct PartOf(#[entities] Entity);

    #[derive(Component, Reflect, Default, PartialEq, Debug)]
    #[relationship_target(relationship = PartOf)]
    #[reflect(Component, Default)]
    struct Parts(Vec<Entity>);

    fn of<T: GetTypeRegistration>() -> (TypeRegistry, ReflectComponent) {
        let mut registry = TypeRegistry::new();
        registry.register::<T>();
        let reflect = registry
            .get_type_data::<ReflectComponent>(core::any::TypeId::of::<T>())
            .unwrap()
            .clone();
        (registry, reflect)
    }

    #[test]
    fn a_table_component_by_reflection() {
        let (registry, reflect) = of::<Table>();
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        // never registered: nothing to find, remove or take
        assert!(!reflect.contains(&entity));
        assert!(reflect.reflect(&entity).is_none());
        reflect.remove(&mut entity);
        assert!(reflect.take(&mut entity).is_none());
        let value = Table {
            text: "one".to_string(),
            count: 1,
        };
        reflect.insert(&mut entity, &value, &registry);
        assert!(reflect.contains(&entity));
        assert_eq!(entity.get::<Table>(), Some(&value));
        assert_eq!(entity.get::<Needed>(), Some(&Needed(0)));
        assert_eq!(
            reflect
                .reflect(&entity)
                .unwrap()
                .as_any()
                .downcast_ref::<Table>(),
            Some(&value)
        );
        // a patch naming one field leaves the other
        let mut patch = bevy_reflect::structs::DynamicStruct::default();
        patch.insert("count", 2u32);
        reflect.apply(&mut entity, &patch);
        assert_eq!(entity.get::<Table>().unwrap().text, "one");
        assert_eq!(entity.get::<Table>().unwrap().count, 2);
        // read as typed, the write through reflection is a change
        reflect
            .reflect_mut(&mut entity)
            .unwrap()
            .as_any_mut()
            .downcast_mut::<Table>()
            .unwrap()
            .count = 3;
        let taken = reflect.take(&mut entity).unwrap();
        assert_eq!(taken.downcast_ref::<Table>().unwrap().count, 3);
        assert!(!entity.contains::<Table>());
    }

    #[test]
    fn a_custom_implementation_starts_from_the_types_own() {
        let (registry, reflect) = of::<Table>();
        assert!(reflect.fn_pointers().is_none());
        let custom = ReflectComponent::new(ReflectComponentFns {
            remove: |_| {},
            ..ReflectComponentFns::new::<Table>()
        });
        assert!(custom.fn_pointers().is_some());
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        custom.insert(&mut entity, &Table::default(), &registry);
        custom.remove(&mut entity);
        assert!(custom.contains(&entity));
        assert!(custom.reflect(&entity).is_some());
        assert_eq!(
            custom.take(&mut entity).unwrap().downcast_ref::<Table>(),
            Some(&Table::default())
        );
    }

    #[test]
    fn a_sparse_and_an_aligned_component_by_reflection() {
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        let (registry, sparse) = of::<Sparse>();
        sparse.insert(&mut entity, &Sparse("a".to_string()), &registry);
        sparse.insert(&mut entity, &Sparse("b".to_string()), &registry);
        assert_eq!(entity.get::<Sparse>(), Some(&Sparse("b".to_string())));
        let taken = sparse.take(&mut entity).unwrap();
        assert_eq!(
            taken.downcast_ref::<Sparse>(),
            Some(&Sparse("b".to_string()))
        );
        let (registry, aligned) = of::<Aligned>();
        aligned.insert(&mut entity, &Aligned(7), &registry);
        assert_eq!(entity.get::<Aligned>(), Some(&Aligned(7)));
        aligned.remove(&mut entity);
        assert!(!entity.contains::<Aligned>());
    }

    #[test]
    fn a_value_is_dropped_once() {
        let (registry, reflect) = of::<Counted>();
        let count = Counted::default();
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        reflect.insert(&mut entity, &count, &registry);
        assert_eq!(Arc::strong_count(&count.0), 2);
        reflect.insert(&mut entity, &count, &registry);
        assert_eq!(Arc::strong_count(&count.0), 2);
        let taken = reflect.take(&mut entity).unwrap();
        assert_eq!(Arc::strong_count(&count.0), 2);
        drop(taken);
        assert_eq!(Arc::strong_count(&count.0), 1);
        reflect.insert(&mut entity, &count, &registry);
        reflect.remove(&mut entity);
        assert_eq!(Arc::strong_count(&count.0), 1);
    }

    #[test]
    fn an_immutable_component_is_replaced_whole() {
        let (registry, reflect) = of::<Fixed>();
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        let mut map = EntityHashMap::<Entity>::default();
        for count in [1, 2] {
            reflect.apply_or_insert_mapped(
                &mut entity,
                &Fixed(count),
                &registry,
                &mut map,
                RelationshipHookMode::Run,
            );
            assert_eq!(entity.get::<Fixed>(), Some(&Fixed(count)));
        }
    }

    #[test]
    #[should_panic(expected = "Cannot call `ReflectComponent::apply` on component")]
    fn an_immutable_component_refuses_a_patch() {
        let (registry, reflect) = of::<Fixed>();
        let mut world = World::new();
        let mut entity = world.spawn_empty();
        reflect.insert(&mut entity, &Fixed(1), &registry);
        reflect.apply(&mut entity, &Fixed(2));
    }

    #[test]
    fn a_relationship_is_mapped_and_kept_whole() {
        let (registry, reflect) = of::<PartOf>();
        let mut world = World::new();
        let [saved, whole, other] = [(); 3].map(|_| world.spawn_empty().id());
        let part = world.spawn_empty().id();
        let mut map = EntityHashMap::<Entity>::default();
        map.insert(saved, whole);
        reflect.apply_or_insert_mapped(
            &mut world.entity_mut(part),
            &PartOf(saved),
            &registry,
            &mut map,
            RelationshipHookMode::Run,
        );
        assert_eq!(world.get::<PartOf>(part), Some(&PartOf(whole)));
        assert_eq!(world.get::<Parts>(whole).unwrap().0, [part]);
        // moved to another whole, then let go
        reflect.insert(&mut world.entity_mut(part), &PartOf(other), &registry);
        assert!(world.get::<Parts>(whole).is_none());
        assert_eq!(world.get::<Parts>(other).unwrap().0, [part]);
        assert!(reflect.take(&mut world.entity_mut(part)).is_some());
        assert!(world.get::<Parts>(other).is_none());
        // skipped, the other side is left to the caller
        reflect.apply_or_insert_mapped(
            &mut world.entity_mut(part),
            &PartOf(saved),
            &registry,
            &mut map,
            RelationshipHookMode::Skip,
        );
        assert!(world.get::<Parts>(whole).is_none());
    }

    #[test]
    fn a_component_copies_to_a_world_numbering_it_otherwise() {
        let (registry, reflect) = of::<Table>();
        let mut source = World::new();
        let mut destination = World::new();
        destination.register_component::<Sparse>();
        let value = Table {
            text: "kept".to_string(),
            count: 4,
        };
        let from = source.spawn(value.clone()).id();
        let to = destination.spawn_empty().id();
        reflect.copy(&source, &mut destination, from, to, &registry);
        assert_eq!(destination.get::<Table>(to), Some(&value));
        assert_eq!(source.get::<Table>(from), Some(&value));
    }
}
